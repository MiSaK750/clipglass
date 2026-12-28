use std::{mem::size_of, sync::Mutex, thread, time::Duration};

use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
            SendInput, VIRTUAL_KEY, VK_CONTROL, VK_V, KEYEVENTF_UNICODE, VK_RETURN, VK_TAB
        },
        WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
    },
};

/// Okno, které bylo v popředí těsně před otevřením popupu.
#[derive(Default)]
pub struct PrevWindow(Mutex<usize>);

impl PrevWindow {
    fn get(&self) -> usize {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn remember(&self) {
        let hwnd = unsafe { GetForegroundWindow() };
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = hwnd.0 as usize;
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_ctrl_v() -> Result<(), String> {
    let inputs = [
        key(VK_CONTROL, false),
        key(VK_V, false),
        key(VK_V, true),
        key(VK_CONTROL, true),
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(format!(
            "SendInput odeslal {sent} z {} událostí (cílové okno může běžet jako správce)",
            inputs.len()
        ));
    }
    Ok(())
}

fn focus_previous(prev: &PrevWindow) -> Result<(), String> {
    let raw = prev.get();
    if raw == 0 {
        return Err("Není známé okno, do kterého vložit".into());
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    if !unsafe { SetForegroundWindow(hwnd) }.as_bool() {
        return Err("Nepodařilo se vrátit fokus do původního okna".into());
    }
    thread::sleep(Duration::from_millis(80)); // než okno převezme fokus
    Ok(())
}

/// Vrátí fokus do původního okna a pošle Ctrl+V.
pub fn paste_into_previous(prev: &PrevWindow) -> Result<(), String> {
    if !crate::keyhook::no_focus_session() {
        focus_previous(prev)?;
    }
    send_ctrl_v()
}

fn unit(code: u16, up: bool) -> INPUT {
    let flags = if up {
        KEYBD_EVENT_FLAGS(KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0)
    } else {
        KEYEVENTF_UNICODE
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: code,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_unicode(text: &str) -> Result<(), String> {
    let mut inputs: Vec<INPUT> = Vec::new();
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => inputs.extend([key(VK_RETURN, false), key(VK_RETURN, true)]),
            '\t' => inputs.extend([key(VK_TAB, false), key(VK_TAB, true)]),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf).iter() {
                    inputs.push(unit(*u, false));
                    inputs.push(unit(*u, true));
                }
            }
        }
    }
    for chunk in inputs.chunks(400) {
        let sent = unsafe { SendInput(chunk, size_of::<INPUT>() as i32) };
        if sent as usize != chunk.len() {
            return Err(format!(
                "SendInput odeslal {sent} z {} událostí (cílové okno může běžet jako správce)",
                chunk.len()
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// Vrátí fokus do původního okna a napíše text jako Unicode vstup (schránka zůstane netknutá).
pub fn type_into_previous(prev: &PrevWindow, text: &str) -> Result<(), String> {
    if !crate::keyhook::no_focus_session() {
        focus_previous(prev)?;
    }
    send_unicode(text)
}