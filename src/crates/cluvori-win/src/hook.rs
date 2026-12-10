//! The double-tap shortcut (spec 4.4; issue #4): low-level keyboard and mouse hooks on their own
//! thread. Windows removes hooks that answer slowly, so the callbacks only feed the detector and
//! send a message; showing the bar happens on the receiving side.

use cluvori_core::tap::{Detector, Input, Mod};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
    VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

/// 0 = off, 1 = Ctrl, 2 = Shift, 3 = Alt.
static WANT: AtomicU8 = AtomicU8::new(0);
static DETECTOR: Mutex<Detector> = Mutex::new(Detector::new());
static TX: OnceLock<Sender<()>> = OnceLock::new();

/// Which modifier opens the bar when tapped twice; None turns the double tap off.
pub fn set_mode(m: Option<Mod>) {
    let v = match m {
        None => 0,
        Some(Mod::Ctrl) => 1,
        Some(Mod::Shift) => 2,
        Some(Mod::Alt) => 3,
    };
    WANT.store(v, Ordering::Relaxed);
}

fn want() -> Option<Mod> {
    match WANT.load(Ordering::Relaxed) {
        1 => Some(Mod::Ctrl),
        2 => Some(Mod::Shift),
        3 => Some(Mod::Alt),
        _ => None,
    }
}

/// Installs the hooks on a new thread. Each double tap sends `()` on `tx`. Call once.
pub fn start(tx: Sender<()>) {
    if TX.set(tx).is_err() {
        return;
    }
    std::thread::Builder::new()
        .name("cluvori-hook".into())
        .spawn(|| {
            // SAFETY: hooks are installed on this thread, which then pumps messages forever so
            // Windows can call them; the callbacks only touch statics.
            unsafe {
                let module = GetModuleHandleW(None).ok();
                let hinst = module.map(|m| m.into());
                let _k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), hinst, 0);
                let _m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), hinst, 0);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .ok();
}

fn feed(input: Input, t: u64) {
    let Some(m) = want() else { return };
    let hit = DETECTOR
        .lock()
        .map(|mut d| d.feed(m, input, t))
        .unwrap_or(false);
    if hit {
        if let Some(tx) = TX.get() {
            let _ = tx.send(());
        }
    }
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points to a KBDLLHOOKSTRUCT for this call.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Keys sent by programs (remote tools, macros) never count.
        if k.flags.0 & LLKHF_INJECTED.0 == 0 {
            let msg = wparam.0 as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            let vk = k.vkCode as u16;
            let m = if [VK_LCONTROL.0, VK_RCONTROL.0, VK_CONTROL.0].contains(&vk) {
                Some(Mod::Ctrl)
            } else if [VK_LSHIFT.0, VK_RSHIFT.0, VK_SHIFT.0].contains(&vk) {
                Some(Mod::Shift)
            } else if [VK_LMENU.0, VK_RMENU.0, VK_MENU.0].contains(&vk) {
                Some(Mod::Alt)
            } else {
                None
            };
            match (m, down, up) {
                (Some(m), true, _) => feed(Input::Mod(m, true), k.time as u64),
                (Some(m), _, true) => feed(Input::Mod(m, false), k.time as u64),
                (None, true, _) => feed(Input::Other, k.time as u64),
                _ => {}
            }
        }
    }
    // SAFETY: passes the event on unchanged, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        let press = [
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
            WM_MOUSEWHEEL,
            WM_MOUSEHWHEEL,
        ]
        .contains(&msg);
        if press {
            // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT for this call.
            let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            // Ctrl+click and Ctrl+wheel are not taps.
            feed(Input::Other, m.time as u64);
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// A full-screen game, video or presentation is in front (spec 4.4: the double tap is ignored).
pub fn fullscreen_in_front() -> bool {
    // SAFETY: plain query.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| {
        s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE
    })
}
