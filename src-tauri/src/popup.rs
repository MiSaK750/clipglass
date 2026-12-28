//! Pomocné funkce pro okno popupu.

use std::ffi::c_void;

use windows::Win32::{
    Foundation::HWND,
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
    UI::{
        WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
            IsWindowVisible, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE,
            SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE,
        },
    },
};

fn hwnd(raw: usize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Okno s tímto stylem se kliknutím neaktivuje, takže aplikace pod ním si drží fokus.
pub fn set_no_activate(raw: usize, on: bool) {
    unsafe {
        let h = hwnd(raw);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let flag = WS_EX_NOACTIVATE.0 as isize;
        let next = if on { ex | flag } else { ex & !flag };
        if next != ex {
            SetWindowLongPtrW(h, GWL_EXSTYLE, next);
        }
    }
}

/// Zobrazí okno bez převzetí fokusu.
pub fn show_no_activate(raw: usize) {
    unsafe {
        let _ = ShowWindow(hwnd(raw), SW_SHOWNOACTIVATE);
    }
}

/// Skryje okno přímo přes Win32. Tauri o oknu ukázaném přes `show_no_activate` neví,
/// takže jeho `hide()` by u něj nic neudělalo.
pub fn hide(raw: usize) {
    unsafe {
        let _ = ShowWindow(hwnd(raw), SW_HIDE);
    }
}

/// Skutečná viditelnost okna (ne to, co si myslí Tauri).
pub fn is_visible(raw: usize) -> bool {
    unsafe { IsWindowVisible(hwnd(raw)).as_bool() }
}

/// Přesune opravdový fokus na okno. Windows běžně nedovolí procesu přebrat popředí, když ho
/// právě drží jiná aplikace, proto se na chvíli připojíme k její frontě vstupu.
pub fn activate(raw: usize) {
    unsafe {
        let h = hwnd(raw);
        let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let our_thread = GetCurrentThreadId();
        let attached = fg_thread != 0
            && fg_thread != our_thread
            && AttachThreadInput(our_thread, fg_thread, true).as_bool();
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        if attached {
            let _ = AttachThreadInput(our_thread, fg_thread, false);
        }
    }
}

/// Je okno opravdu v popředí (má fokus)?
pub fn is_foreground(raw: usize) -> bool {
    unsafe { GetForegroundWindow() == hwnd(raw) }
}
