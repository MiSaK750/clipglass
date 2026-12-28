use std::{io, path::PathBuf, thread, time::Duration};

use arboard::{Clipboard, ImageData};
use clipboard_master::{CallbackResult, ClipboardHandler, Master};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::{
    core::{w, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND},
        System::{
            DataExchange::{GetClipboardOwner, IsClipboardFormatAvailable, RegisterClipboardFormatW},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId},
    },
};

use crate::images;
use crate::paste::{self, PrevWindow};
use crate::store::{Item, KIND_IMAGE, KIND_RAM, KIND_TEXT, Store};

const MAX_FILES_PER_COPY: usize = 20;

enum Content {
    Files(Vec<PathBuf>),
    Text(String),
    Image(ImageData<'static>),
}

/// Správci hesel nastavují tento příznak, takovou schránku nezapisujeme.
fn is_excluded() -> bool {
    unsafe {
        let fmt = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        fmt != 0 && IsClipboardFormatAvailable(fmt).is_ok()
    }
}

/// Pořadí: obrázkové soubory (Průzkumník) → text → bitmapa.
/// Text je před bitmapou, protože třeba Excel dává do schránky obojí.
fn read_clipboard() -> Option<Content> {
    for _ in 0..5 {
        let Ok(mut cb) = Clipboard::new() else {
            thread::sleep(Duration::from_millis(30));
            continue;
        };
        if let Ok(files) = cb.get().file_list() {
            let imgs: Vec<PathBuf> = files
                .into_iter()
                .filter(|p| images::is_image_file(p))
                .take(MAX_FILES_PER_COPY)
                .collect();
            if !imgs.is_empty() {
                return Some(Content::Files(imgs));
            }
        }
        match cb.get_text() {
            Ok(t) if !t.trim().is_empty() => return Some(Content::Text(t)),
            Err(arboard::Error::ClipboardOccupied) => {
                thread::sleep(Duration::from_millis(30));
                continue;
            }
            _ => {}
        }
        return cb
            .get_image()
            .ok()
            .map(|i| Content::Image(i.to_owned_img()));
    }
    None
}

struct Source {
    exe: Option<String>,
    titles: Vec<String>,
}

fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/']).next().map(str::to_lowercase)
    }
}

fn window_info(hwnd: HWND) -> (Option<String>, Option<String>) {
    if hwnd.is_invalid() {
        return (None, None);
    }
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut buf);
        let title = (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]));
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32));
        let exe = if pid != 0 { exe_name(pid) } else { None };
        (exe, title)
    }
}

/// Program a okna, ze kterých se kopíruje (vlastník schránky, jinak okno v popředí).
fn clipboard_source() -> Source {
    let owner = unsafe { GetClipboardOwner() }.unwrap_or_default();
    let foreground = unsafe { GetForegroundWindow() };
    let (exe_o, title_o) = window_info(owner);
    let (exe_f, title_f) = window_info(foreground);
    Source {
        exe: exe_o.or(exe_f),
        titles: [title_o, title_f].into_iter().flatten().collect(),
    }
}

struct Handler {
    app: AppHandle,
}

impl Handler {
    fn save(&self, kind: &str, content: &str) {
        match self.app.state::<Store>().add(kind, content) {
            Ok(()) => {
                let _ = self.app.emit("history-changed", ());
            }
            Err(e) => eprintln!("uložení do historie selhalo: {e}"),
        }
    }
}

impl ClipboardHandler for Handler {
    fn on_clipboard_change(&mut self) -> CallbackResult {
        let store = self.app.state::<Store>();
        if store.is_suppressed()
            || store.is_paused()
            || !store.module_enabled("history")
            || is_excluded()
        {
            return CallbackResult::Next;
        }
        let source = clipboard_source();
        if let Some(e) = &source.exe {
            store.set_last_source(e);
        }
        if store.blocked_source(source.exe.as_deref(), &source.titles) {
            return CallbackResult::Next;
        }
        match read_clipboard() {
            Some(Content::Files(paths)) => {
                for p in paths {
                    let path = p.to_string_lossy();
                    if !store.blocked_text(&path) {
                        self.save(KIND_IMAGE, &path);
                    }
                }
            }
            Some(Content::Text(text)) => {
                if text.len() <= store.max_text_bytes() && !store.blocked_text(&text) {
                    self.save(KIND_TEXT, &text);
                }
            }
            Some(Content::Image(img)) => images::handle_bitmap(self.app.clone(), img),
            None => {}
        }
        CallbackResult::Next
    }

    fn on_clipboard_error(&mut self, error: io::Error) -> CallbackResult {
        eprintln!("clipboard error: {error}");
        CallbackResult::Next
    }
}

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let mut master = match Master::new(Handler { app }) {
            Ok(m) => m,
            Err(e) => return eprintln!("nelze spustit sledování schránky: {e}"),
        };
        if let Err(e) = master.run() {
            eprintln!("sledování schránky skončilo: {e}");
        }
    });
}

#[tauri::command]
pub fn get_items(
    query: String,
    offset: usize,
    limit: usize,
    filter: String,
    store: State<Store>,
) -> Result<Vec<Item>, String> {
    store.list(&query, offset, limit.min(1000), &filter)
}

#[tauri::command]
pub fn copy_secret(text: String, store: State<Store>) -> Result<(), String> {
    store.suppress_clipboard(Duration::from_millis(1000));
    Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| e.to_string())
}

/// Zapíše položku do schránky, vloží ji do původního okna a podle nastavení skryje popup.
#[tauri::command]
pub async fn copy_item(
    id: i64,
    app: AppHandle,
    store: State<'_, Store>,
    prev: State<'_, PrevWindow>,
) -> Result<(), String> {
    let (kind, content) = store.get(id)?;
    match kind.as_str() {
        KIND_TEXT => Clipboard::new()
            .and_then(|mut c| c.set_text(content))
            .map_err(|e| e.to_string())?,
        KIND_IMAGE | KIND_RAM => {
            let img = if kind == KIND_IMAGE {
                image::open(&content).map_err(|e| format!("Soubor nelze otevřít: {e}"))?
            } else {
                let bytes = store.ram_bytes(&content).ok_or("Obrázek už v paměti není")?;
                image::load_from_memory(&bytes).map_err(|e| e.to_string())?
            };
            // vlastní zápis nesmí vytvořit novou položku, jen posunout tuhle nahoru
            store.suppress_clipboard(Duration::from_millis(800));
            Clipboard::new()
                .and_then(|mut c| c.set_image(images::to_clipboard_image(&img)))
                .map_err(|e| e.to_string())?;
            store.touch(id)?;
        }
        other => return Err(format!("nepodporovaný typ položky: {other}")),
    }

    let close = {
        let c = store.close_after();
        if kind == KIND_TEXT { c.text } else { c.image }
    };
    if !close {
        store.block_hide_for(Duration::from_millis(800));
    }
    let pasted = paste::paste_into_previous(&prev);
    if close {
        crate::hide_window(&app);
    }
    pasted
}