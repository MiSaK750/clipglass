#![allow(unsafe_op_in_unsafe_fn)]
//! Nízkoúrovňové hooky klávesnice a myši. Když je popup vidět, ale nemá fokus, přesměrují klávesy
//! do něj a (v režimu bez převzetí fokusu) nepustí kliky a kolečko myši k aplikaci pod ním.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{channel, Sender},
    Mutex, MutexGuard, OnceLock,
};
use std::thread;

use serde::Serialize;
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_BACK,
            VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
            VK_LMENU, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RWIN,
            VK_SHIFT, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
            SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
            MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
            WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
            WM_SYSKEYUP, WM_XBUTTONDOWN,
        },
    },
};

#[derive(Clone, Debug, Serialize)]
pub struct KeyInput {
    /// DOM název klávesy (ArrowDown, Enter, …) nebo znak písmene u zkratek s Ctrl
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    /// napsaný znak (jen bez Ctrl)
    pub text: Option<String>,
}

#[derive(Clone, Debug)]
pub enum HookEvent {
    Key(KeyInput),
    /// klik myši mimo popup (v režimu bez převzetí fokusu)
    OutsideClick,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static NO_FOCUS_SESSION: AtomicBool = AtomicBool::new(false);
static BLOCK_MOUSE: AtomicBool = AtomicBool::new(false);
static SENDER: OnceLock<Sender<HookEvent>> = OnceLock::new();
static SWALLOWED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// obdélník popupu ve fyzických pixelech: levý, horní, pravý, dolní okraj
static POPUP_RECT: Mutex<[i32; 4]> = Mutex::new([0; 4]);

fn swallowed() -> MutexGuard<'static, Vec<u32>> {
    SWALLOWED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Zapne nebo vypne přesměrování kláves do popupu. Vypnutí zruší i blokování myši.
pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::SeqCst);
    if !on {
        BLOCK_MOUSE.store(false, Ordering::SeqCst);
        swallowed().clear();
    }
}

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Popup je otevřený v režimu „bez převzetí fokusu“.
pub fn set_no_focus_session(on: bool) {
    NO_FOCUS_SESSION.store(on, Ordering::SeqCst);
}

pub fn no_focus_session() -> bool {
    NO_FOCUS_SESSION.load(Ordering::SeqCst)
}

/// Kliky a kolečko myši mimo popup se zahodí (zapnout až po `set_popup_rect`).
pub fn set_block_mouse(on: bool) {
    BLOCK_MOUSE.store(on, Ordering::SeqCst);
}

pub fn set_popup_rect(left: i32, top: i32, right: i32, bottom: i32) {
    *POPUP_RECT.lock().unwrap_or_else(|e| e.into_inner()) = [left, top, right, bottom];
}

const NAMED: [(VIRTUAL_KEY, &str); 12] = [
    (VK_UP, "ArrowUp"),
    (VK_DOWN, "ArrowDown"),
    (VK_LEFT, "ArrowLeft"),
    (VK_RIGHT, "ArrowRight"),
    (VK_RETURN, "Enter"),
    (VK_ESCAPE, "Escape"),
    (VK_TAB, "Tab"),
    (VK_BACK, "Backspace"),
    (VK_DELETE, "Delete"),
    (VK_HOME, "Home"),
    (VK_END, "End"),
    (VK_PRIOR, "PageUp"),
];

fn key_name(vk: u32) -> Option<&'static str> {
    if vk == u32::from(VK_NEXT.0) {
        return Some("PageDown");
    }
    NAMED.iter().find(|(k, _)| u32::from(k.0) == vk).map(|(_, n)| *n)
}

fn is_modifier(vk: u32) -> bool {
    // Shift, Ctrl, Alt (včetně levých/pravých variant), Win, Caps Lock
    matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0x14)
}

fn pressed(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0 }
}

/// Znak, který klávesa napíše při daných modifikátorech (rozložení podle okna v popředí).
fn translate(vk: u32, scan: u32, shift: bool, altgr: bool) -> Option<String> {
    unsafe {
        let mut state = [0u8; 256];
        if shift {
            state[usize::from(VK_SHIFT.0)] = 0x80;
        }
        if GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 {
            state[usize::from(VK_CAPITAL.0)] = 0x01;
        }
        if altgr {
            state[usize::from(VK_CONTROL.0)] = 0x80;
            state[usize::from(VK_MENU.0)] = 0x80;
        }
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        let mut buf = [0u16; 8];
        // příznak 4: nezasahovat do stavu mrtvých kláves cílové aplikace
        let n = ToUnicodeEx(vk, scan, &state, &mut buf, 0x4, Some(layout));
        if n <= 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buf[..n as usize]);
        if text.chars().any(char::is_control) {
            None
        } else {
            Some(text)
        }
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || !ACTIVE.load(Ordering::SeqCst) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    let msg = wparam.0 as u32;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let vk = info.vkCode;

    // vlastní vkládání (SendInput), modifikátory, Alt+… a Win+… (globální zkratky, Alt+Tab) projdou
    let alt_left = pressed(VK_LMENU);
    let win = pressed(VK_LWIN) || pressed(VK_RWIN);
    if !(down || up)
        || (info.flags.0 & LLKHF_INJECTED.0) != 0
        || is_modifier(vk)
        || alt_left
        || win
    {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    if up {
        let mut s = swallowed();
        if let Some(pos) = s.iter().position(|v| *v == vk) {
            s.remove(pos);
            return LRESULT(1);
        }
        drop(s);
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let ctrl_down = pressed(VK_CONTROL);
    let altgr = pressed(VK_RMENU) && ctrl_down;
    let shift = pressed(VK_SHIFT);
    let ctrl = ctrl_down && !altgr;

    let name = key_name(vk);
    let (key, text) = if let Some(n) = name {
        (n.to_string(), None)
    } else if ctrl {
        // zkratky s Ctrl (Ctrl+D …): pošleme písmeno bez modifikátorů
        match translate(vk, info.scanCode, false, false) {
            Some(c) => (c.to_lowercase(), None),
            None => return CallNextHookEx(None, code, wparam, lparam),
        }
    } else {
        match translate(vk, info.scanCode, shift, altgr) {
            Some(t) => (t.clone(), Some(t)),
            None => return CallNextHookEx(None, code, wparam, lparam),
        }
    };

    {
        let mut s = swallowed();
        if !s.contains(&vk) {
            s.push(vk);
        }
    }
    if let Some(tx) = SENDER.get() {
        let _ = tx.send(HookEvent::Key(KeyInput { key, ctrl, shift, text }));
    }
    LRESULT(1)
}

/// Zahazuje stisky tlačítek a kolečko myši mimo popup. Pohyb kurzoru a uvolnění tlačítek projdou,
/// takže se nic nezasekne.
unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || !ACTIVE.load(Ordering::SeqCst) || !BLOCK_MOUSE.load(Ordering::SeqCst) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    if info.flags & LLMHF_INJECTED != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let msg = wparam.0 as u32;
    let is_down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
    let is_wheel = matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
    if !(is_down || is_wheel) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let [l, t, r, b] = *POPUP_RECT.lock().unwrap_or_else(|e| e.into_inner());
    let inside = info.pt.x >= l && info.pt.x < r && info.pt.y >= t && info.pt.y < b;
    if inside {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if is_down {
        if let Some(tx) = SENDER.get() {
            let _ = tx.send(HookEvent::OutsideClick);
        }
    }
    LRESULT(1)
}

/// Spustí vlákno s hooky. `on_event` dostává klávesy a kliky, které hook zachytil.
pub fn start(on_event: impl Fn(HookEvent) + Send + 'static) {
    let (tx, rx) = channel::<HookEvent>();
    if SENDER.set(tx).is_err() {
        return; // už běží
    }
    // předávání dál běží mimo hook, ten musí vrátit řízení rychle
    thread::spawn(move || {
        for event in rx {
            on_event(event);
        }
    });
    thread::spawn(|| unsafe {
        let hinst = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hinst, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        if let Err(e) = &keyboard {
            eprintln!("klávesový hook se nepodařilo nainstalovat: {e}");
        }
        if let Err(e) = &mouse {
            eprintln!("hook myši se nepodařilo nainstalovat: {e}");
        }
        if keyboard.is_ok() || mouse.is_ok() {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
        }
    });
}
