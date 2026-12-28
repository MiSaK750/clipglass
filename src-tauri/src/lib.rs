use std::{
    collections::HashMap,
    sync::{atomic::Ordering, Mutex},
};

use tauri::{
    menu::{Menu, MenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use window_vibrancy::apply_acrylic;

#[cfg(target_os = "windows")]
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
        GUITHREADINFO,
    },
};

mod clipboard;
mod favs;
mod images;
mod paste;
mod picker;
mod store;
mod keyhook;
mod popup;

/// Zaregistrované globální zkratky a modul, který každá otevírá.
#[derive(Default)]
struct Hotkeys(Mutex<Vec<(Shortcut, String)>>);

/// (x, horní hrana, spodní hrana) textového kurzoru; fallback je myš.
#[cfg(target_os = "windows")]
fn anchor_rect() -> Option<(i32, i32, i32)> {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_invalid() {
            let tid = GetWindowThreadProcessId(fg, None);
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(tid, &mut info).is_ok() && !info.hwndCaret.is_invalid() {
                let mut tl = POINT { x: info.rcCaret.left, y: info.rcCaret.top };
                let mut br = POINT { x: info.rcCaret.left, y: info.rcCaret.bottom };
                if ClientToScreen(info.hwndCaret, &mut tl).as_bool()
                    && ClientToScreen(info.hwndCaret, &mut br).as_bool()
                {
                    return Some((tl.x, tl.y, br.y));
                }
            }
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        Some((p.x, p.y, p.y + 24))
    }
}

fn place_window(w: &tauri::WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        let Some((x, top, bottom)) = anchor_rect() else { return };
        let Ok(size) = w.outer_size() else { return };
        let (ww, wh) = (size.width as i32, size.height as i32);
        let gap = 8;
        let (mut px, mut py) = (x, bottom + gap);

        if let Ok(Some(m)) = w.monitor_from_point(x as f64, top as f64) {
            let (mp, ms) = (m.position(), m.size());
            let (right, bottom_edge) = (mp.x + ms.width as i32, mp.y + ms.height as i32);
            if py + wh > bottom_edge {
                py = top - gap - wh; // nevejde se pod kurzor → nad něj
            }
            px = px.clamp(mp.x, (right - ww).max(mp.x));
            py = py.clamp(mp.y, (bottom_edge - wh).max(mp.y));
        }
        let _ = w.set_position(tauri::PhysicalPosition::new(px, py));
    }
}

/// Zavřené okno otevře v daném režimu. Otevřené okno nechá rozhodnout frontend
/// (přepnout záložku, nebo zavřít).
fn raw_hwnd(w: &tauri::WebviewWindow) -> Option<usize> {
    w.hwnd().ok().map(|h| h.0 as usize)
}

/// Jediné místo, kudy se okno schovává (vypne i přesměrování kláves).
pub(crate) fn hide_window(app: &AppHandle) {
    keyhook::set_active(false);
    keyhook::set_no_focus_session(false);
    let _ = app.emit("kbd-capture", false);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        if let Some(raw) = raw_hwnd(&w) {
            popup::hide(raw);
        }
    }
}

fn toggle_window(app: &AppHandle, mode: &str) {
    let Some(w) = app.get_webview_window("main") else { return };
    update_tray_tooltip(app);

    let visible = match raw_hwnd(&w) {
        Some(raw) => popup::is_visible(raw),
        None => w.is_visible().unwrap_or(false),
    };
    if visible {
        // okno bez fokusu (režim bez převzetí fokusu): zkratka ho zavře nebo přepne záložku
        let focused = keyhook::no_focus_session() || w.is_focused().unwrap_or(false);
        if !focused {
            let _ = w.set_focus();
        }
        let _ = app.emit(
            "hotkey-while-open",
            serde_json::json!({ "mode": mode, "focused": focused }),
        );
        return;
    }

    app.state::<paste::PrevWindow>().remember();
    place_window(&w);
    let no_focus = app.state::<store::Store>().no_focus();
    match (no_focus, raw_hwnd(&w)) {
        (true, Some(raw)) => {
            keyhook::set_no_focus_session(true);
            popup::set_no_activate(raw, true);
            popup::show_no_activate(raw);
            if let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) {
                keyhook::set_popup_rect(
                    pos.x,
                    pos.y,
                    pos.x + size.width as i32,
                    pos.y + size.height as i32,
                );
                keyhook::set_block_mouse(true);
            }
            keyhook::set_active(true);
            let _ = app.emit("kbd-capture", true);
        }
        (_, raw) => {
            keyhook::set_no_focus_session(false);
            if let Some(raw) = raw {
                popup::set_no_activate(raw, false);
            }
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
    let _ = app.emit("popup-shown", mode);
}

/// Otevře online editor vzhledu v prohlížeči (adresa je napevno).
#[tauri::command]
fn open_editor(app: AppHandle) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", "https://misak750.github.io/clipglass/"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    // prohlížeč převezme fokus, popup necháme zavřít
    hide_window(&app);
    Ok(())
}

#[tauri::command]
fn hide_popup(app: AppHandle) -> Result<(), String> {
    hide_window(&app);
    Ok(())
}

/// Okno potřebuje opravdový fokus (psaní do polí v nastavení).
#[tauri::command]
fn popup_activate(app: AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("okno 'main' nenalezeno")?;
    let raw = raw_hwnd(&w).ok_or("okno nemá HWND")?;
    popup::set_no_activate(raw, false);
    popup::activate(raw);
    let _ = w.set_focus();
    if !popup::is_foreground(raw) {
        // aktivace selhala: zůstaneme v režimu bez fokusu, ať klávesy neutečou do aplikace pod oknem
        popup::set_no_activate(raw, true);
        return Err("Okno se nepodařilo aktivovat. Klikni do něj a zkus to znovu.".into());
    }
    keyhook::set_active(false);
    keyhook::set_no_focus_session(false);
    let _ = app.emit("kbd-capture", false);
    Ok(())
}

/// Průvodce prvním spuštěním: zapne vybrané moduly.
#[tauri::command]
fn finish_setup(
    enabled: HashMap<String, bool>,
    autostart: bool,
    app: AppHandle,
    store: State<store::Store>,
) -> Result<store::SettingsView, String> {
    let mut modules = store.modules();
    for name in store::MODULES {
        let on = enabled.get(name).copied().unwrap_or(true);
        if let Some(m) = modules.get_mut(name) {
            m.enabled = on;
        }
    }
    if !modules.values().any(|m| m.enabled) {
        return Err("Vyber aspoň jeden modul".into());
    }
    apply_hotkeys(&app, &modules)?;
    store.set_modules(modules)?;
    store.complete_setup()?;
    if autostart {
        app.autolaunch().enable().map_err(|e| e.to_string())?;
    }
    store.view()
}

fn update_tray_tooltip(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("main") else { return };
    let text = if app.state::<store::Store>().is_paused() {
        "clipglass (sledování pozastaveno)"
    } else {
        "clipglass"
    };
    let _ = tray.set_tooltip(Some(text));
}

#[tauri::command]
fn set_pause(
    kind: String,
    app: AppHandle,
    store: State<store::Store>,
) -> Result<store::SettingsView, String> {
    store.set_pause(&kind)?;
    update_tray_tooltip(&app);
    let _ = app.emit("settings-changed", ());
    store.view()
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(enabled: bool, app: AppHandle) -> Result<bool, String> {
    let manager = app.autolaunch();
    let changed = if enabled { manager.enable() } else { manager.disable() };
    changed.map_err(|e| e.to_string())?;
    manager.is_enabled().map_err(|e| e.to_string())
}

// ---------- globální zkratky ----------

fn parse_hotkey(s: &str) -> Result<Shortcut, String> {
    let sc: Shortcut = s.parse().map_err(|e| format!("Neplatná zkratka „{s}“: {e}"))?;
    if sc.mods.is_empty() {
        return Err(format!("Zkratka „{s}“ musí obsahovat Alt, Ctrl, Shift nebo Win"));
    }
    Ok(sc)
}

/// Zaregistruje zkratky zapnutých modulů (předchozí zruší).
fn apply_hotkeys(app: &AppHandle, modules: &HashMap<String, store::Module>) -> Result<(), String> {
    let mut wanted: Vec<(Shortcut, String)> = Vec::new();
    for (name, m) in modules {
        if !m.enabled || m.hotkey.is_empty() {
            continue;
        }
        let sc = parse_hotkey(&m.hotkey)?;
        if wanted.iter().any(|(s, _)| *s == sc) {
            return Err(format!("Zkratka „{}“ je přiřazená dvakrát", m.hotkey));
        }
        wanted.push((sc, name.clone()));
    }

    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    let mut done: Vec<(Shortcut, String)> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    for (sc, name) in wanted {
        match gs.register(sc) {
            Ok(()) => done.push((sc, name)),
            Err(e) => {
                let text = modules.get(&name).map(|m| m.hotkey.clone()).unwrap_or_default();
                eprintln!("[zkratky] {name}: „{text}“ se nepodařilo zaregistrovat: {e}");
                failed.push(text);
            }
        }
    }
    *app.state::<Hotkeys>().0.lock().unwrap_or_else(|e| e.into_inner()) = done;
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Zkratku nelze zaregistrovat (používá ji možná jiná aplikace): {}",
            failed.join(", ")
        ))
    }
}

#[tauri::command]
fn set_modules(
    modules: HashMap<String, store::Module>,
    app: AppHandle,
    store: State<store::Store>,
) -> Result<store::SettingsView, String> {
    if modules.len() != store::MODULES.len()
        || !store::MODULES.iter().all(|m| modules.contains_key(*m))
    {
        return Err("Neplatná konfigurace modulů".into());
    }
    if !modules.values().any(|m| m.enabled) {
        return Err("Aspoň jeden modul musí zůstat zapnutý".into());
    }
    let old = store.modules();
    if let Err(e) = apply_hotkeys(&app, &modules) {
        let _ = apply_hotkeys(&app, &old); // vrátit původní zkratky
        return Err(e);
    }
    store.set_modules(modules)?;
    store.view()
}

/// Při zachytávání nové zkratky se staré dočasně vypnou, aby je systém nepolkl.
#[tauri::command]
fn pause_hotkeys(app: AppHandle) -> Result<(), String> {
    app.global_shortcut().unregister_all().map_err(|e| e.to_string())
}

#[tauri::command]
fn resume_hotkeys(app: AppHandle, store: State<store::Store>) -> Result<(), String> {
    apply_hotkeys(&app, &store.modules())
}

fn build_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let icon = app
        .default_window_icon()
        .ok_or("Chybí výchozí ikona aplikace")?
        .clone();
    let open = MenuItem::with_id(app, "open", "Otevřít historii", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Ukončit", true, None::<&str>)?;

    let durations = [
        ("pause:5", "5 minut"),
        ("pause:15", "15 minut"),
        ("pause:30", "30 minut"),
        ("pause:60", "1 hodinu"),
        ("pause:120", "2 hodiny"),
        ("pause:240", "4 hodiny"),
        ("pause:480", "8 hodin"),
        ("pause:1440", "24 hodin"),
        ("pause:forever", "Dokud znovu nezapnu"),
    ];
    let pause_items = durations
        .iter()
        .map(|(id, label)| MenuItem::with_id(app, *id, *label, true, None::<&str>))
        .collect::<Result<Vec<_>, _>>()?;
    let resume = MenuItem::with_id(app, "pause:off", "Obnovit sledování", true, None::<&str>)?;
    let mut pause_refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = Vec::new();
    for it in &pause_items {
        pause_refs.push(it);
    }
    pause_refs.push(&resume);
    let pause = Submenu::with_items(app, "Pozastavit sledování", true, &pause_refs)?;
    let menu = Menu::with_items(app, &[&open, &pause, &quit])?;

    TrayIconBuilder::with_id("main")
        .icon(icon)
        .tooltip("clipglass")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => toggle_window(app, "history"),
            "quit" => app.exit(0),
            id if id.starts_with("pause:") => {
                if let Err(e) = app.state::<store::Store>().set_pause(&id["pause:".len()..]) {
                    eprintln!("pozastavení selhalo: {e}");
                }
                update_tray_tooltip(app);
                let _ = app.emit("settings-changed", ());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_window(tray.app_handle(), "history");
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let module = app
                        .state::<Hotkeys>()
                        .0
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .iter()
                        .find(|(s, _)| s == shortcut)
                        .map(|(_, m)| m.clone());
                    if let Some(m) = module {
                        toggle_window(app, &m);
                    }
                })
                .build(),
        )
        .manage(paste::PrevWindow::default())
        .manage(Hotkeys::default())
        .invoke_handler(tauri::generate_handler![
            hide_popup,
            open_editor,
            get_autostart,
            set_autostart,
            set_modules,
            pause_hotkeys,
            resume_hotkeys,
            clipboard::get_items,
            clipboard::copy_item,
            picker::get_catalog,
            picker::get_recent,
            picker::get_favorites,
            picker::toggle_favorite,
            picker::type_text,
            picker::snippet_insert,
            favs::get_fav_cats,
            favs::fav_cat_create,
            favs::fav_cat_rename,
            favs::fav_cat_move,
            favs::fav_cat_delete,
            favs::fav_item_move,
            favs::fav_char_move,
            store::get_settings,
            store::set_persist,
            store::set_limits,
            store::set_close_after,
            store::set_ui,
            store::choose_db_path,
            store::choose_screenshot_dir,
            store::clear_history,
            store::delete_item,
            store::delete_item_and_file,
            store::toggle_favorite_item,
            store::get_thumbnail,
            store::snippet_list,
            store::snippet_save,
            store::snippet_delete,
            store::set_password,
            store::unlock,
            store::lock_history,
            store::remove_password,
            set_pause,
            store::set_privacy_lists,
            store::set_auto_delete,
            store::get_last_source,
            store::theme_select,
            store::preset_save,
            store::preset_delete,
            popup_activate,
            finish_setup,
            clipboard::copy_secret,
            store::regenerate_recovery,
            store::recover_password,
        ])
        .on_window_event(|window, event| {
            let tauri::WindowEvent::Focused(focused) = event else { return };
            let app = window.app_handle();
            if *focused {
                // v režimu bez fokusu může fokus dostat jen vnitřek okna, aniž by bylo v popředí;
                // klávesy pak pořád patří aplikaci pod ním, takže hook nevypínáme
                if keyhook::no_focus_session() {
                    let foreground = app
                        .get_webview_window("main")
                        .and_then(|w| raw_hwnd(&w))
                        .map(popup::is_foreground)
                        .unwrap_or(true);
                    if !foreground {
                        return;
                    }
                }
                keyhook::set_active(false);
                let _ = app.emit("kbd-capture", false);
                return;
            }
            if keyhook::no_focus_session() {
                return; // okno fokus nikdy nemělo, zavírá se klávesou nebo zkratkou
            }
            let Some(store) = window.try_state::<store::Store>() else { return };
            if !store.settings().first_run_done {
                return; // průvodce prvním spuštěním se nezavírá kliknutím vedle
            }
            if store.suppress_hide.load(Ordering::SeqCst) {
                keyhook::set_active(false); // otevřený dialog potřebuje klávesy pro sebe
                return;
            }
            if store.hide_blocked() {
                // nezavírat po vložení: okno zůstane, klávesy ho ale dál ovládají
                keyhook::set_active(true);
                let _ = app.emit("kbd-capture", true);
            } else {
                hide_window(app);
            }
        })
        .setup(|app| {
            let window = app
                .get_webview_window("main")
                .ok_or("okno 'main' nenalezeno")?;

            #[cfg(target_os = "windows")]
            apply_acrylic(&window, Some((20, 30, 50, 35)))?;

            app.manage(store::Store::init(app.handle())?);
            app.manage(picker::Recents::init(app.handle())?);
            app.manage(picker::Favorites::init(app.handle())?);
            app.manage(favs::FavState::init(app.handle())?);
            let hook_app = app.handle().clone();
            keyhook::start(move |event| match event {
                keyhook::HookEvent::Key(input) => {
                    // nouzové zavření nezávislé na okně
                    if input.key == "Escape" && !input.ctrl {
                        hide_window(&hook_app);
                    } else {
                        let _ = hook_app.emit("nav-key", input);
                    }
                }
                keyhook::HookEvent::OutsideClick => hide_window(&hook_app),
            });

            // první spuštění: ukaž průvodce uprostřed obrazovky
            if !app.state::<store::Store>().settings().first_run_done {
                let _ = window.center();
                let _ = window.show();
                let _ = window.set_focus();
            }

            // neúspěšná registrace nesmí zabránit startu, jde opravit v nastavení
            let modules = app.state::<store::Store>().modules();
            if let Err(e) = apply_hotkeys(app.handle(), &modules) {
                eprintln!("zkratky nelze zaregistrovat: {e}");
            }

            clipboard::start(app.handle().clone());
            build_tray(app.handle())?;
            {
                let watch_app = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if keyhook::is_active() {
                        let visible = watch_app
                            .get_webview_window("main")
                            .and_then(|w| raw_hwnd(&w))
                            .map(popup::is_visible)
                            .unwrap_or(false);
                        if !visible {
                            keyhook::set_active(false);
                            keyhook::set_no_focus_session(false);
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("chyba při spuštění aplikace");
}