//! Win and an arrow in full screen.
//!
//! The system moves and halves windows by these keys, but none without a
//! frame, which is what one in full screen is: nothing would happen. So they
//! are caught before the system has them, the window leaves full screen, and
//! the system gets the ones it has a use for then.
//!
//! A thread of its own listens. The system waits for it at every key, and
//! drops a listener that is late, as the window's thread is while it draws
//! its first full screen.
use async_channel::Sender;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_LEFT, VK_LWIN, VK_MENU, VK_RIGHT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
};

/// Win+Up is left alone: there is nothing larger than full screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Down,
    Left,
    Right,
}

/// A key, and who sent it: a program like AutoHotkey takes the arrow sent from
/// here and sends one of its own, which is not the caught one again.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Pressed {
    key: VIRTUAL_KEY,
    by_program: bool,
    mark: usize,
}

/// Marks the keys sent from here, which are not caught again.
const OWN: usize = 0x6D61_6E67;
/// A key no program has a use for. Without one between them, Win going down
/// and up opens the Start menu.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

static WANTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The listening thread, as the window's knows it.
    static LISTENER: Cell<Option<u32>> = const { Cell::new(None) };
    // The rest is the listening thread's.
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    /// The arrow caught, until it is up: the system never saw it go down.
    static HELD: Cell<Option<Pressed>> = const { Cell::new(None) };
    static TELL: RefCell<Option<Sender<Arrow>>> = const { RefCell::new(None) };
}

/// Whether the app has the window in front. A test's has none, and must not
/// listen to the keyboard.
fn in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; `process` is a local.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    process == std::process::id()
}
fn down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a plain query.
    unsafe { GetAsyncKeyState(key.0.into()) < 0 }
}
fn send(keys: &[(VIRTUAL_KEY, bool)]) {
    let inputs: Vec<_> = keys
        .iter()
        .map(|&(key, up)| {
            let extended =
                if key == NOTHING { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_EXTENDEDKEY };
            let up = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        // SAFETY: a plain query.
                        wScan: unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) } as u16,
                        dwFlags: extended | up,
                        dwExtraInfo: OWN,
                        ..Default::default()
                    },
                },
            }
        })
        .collect();
    // SAFETY: the inputs are whole and live through the call.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// Catches the arrows and tells of them, or no longer. The keyboard is only
/// listened to while the window is in full screen and in front.
pub fn watch(on: bool, tell: &Sender<Arrow>) {
    WANTED.store(on, Ordering::Relaxed);
    if on && LISTENER.get().is_none() && in_front() {
        LISTENER.set(listen(tell.clone()))
    }
    if let Some(thread) = LISTENER.get() {
        // SAFETY: a plain call; the thread has a queue, and lasts.
        let _ = unsafe { PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}
/// Starts the listening thread. It waits for a message each time
/// [`WANTED`] changes.
fn listen(tell: Sender<Arrow>) -> Option<u32> {
    let (ready, started) = std::sync::mpsc::channel();
    let run = move || {
        TELL.set(Some(tell));
        let mut message = MSG::default();
        // SAFETY: `message` is a local. The first call makes the queue.
        unsafe {
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            let _ = ready.send(GetCurrentThreadId());
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                if message.message == WM_APP {
                    settle()
                }
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("arrows".into()).spawn(run) {
        log::warn!("Win and an arrow do nothing in full screen: {e}");
    }
    started.recv().ok()
}
/// Has the hook while it is wanted, and until nothing is left to hear.
fn settle() {
    if WANTED.load(Ordering::Relaxed) {
        if HOOK.get().is_some() {
            return;
        }
        // SAFETY: the callback is this module's, and this thread takes
        // messages.
        let hook = unsafe {
            GetModuleHandleW(None)
                .and_then(|m| SetWindowsHookExW(WH_KEYBOARD_LL, Some(caught), Some(m.into()), 0))
        };
        match hook {
            Ok(hook) => HOOK.set(Some(hook)),
            Err(e) => log::warn!("Win and an arrow do nothing in full screen: {e}"),
        }
    } else if HELD.get().is_none()
        && let Some(hook) = HOOK.take()
    {
        // SAFETY: the hook set above, once.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

unsafe extern "system" fn caught(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: what the system passes with this code.
        let key = unsafe { &*(info.0 as *const KBDLLHOOKSTRUCT) };
        let pressed = Pressed {
            key: VIRTUAL_KEY(key.vkCode as u16),
            by_program: key.flags.contains(LLKHF_INJECTED),
            mark: key.dwExtraInfo,
        };
        if pressed.mark != OWN && takes(pressed, key.flags.contains(LLKHF_UP)) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes on what came.
    unsafe { CallNextHookEx(None, code, message, info) }
}
/// Whether the key goes no further.
fn takes(pressed: Pressed, up: bool) -> bool {
    if HELD.get() == Some(pressed) {
        if up {
            HELD.set(None);
            settle()
        }
        return true;
    }
    let arrow = match pressed.key {
        VK_DOWN => Arrow::Down,
        VK_LEFT => Arrow::Left,
        VK_RIGHT => Arrow::Right,
        _ => return false,
    };
    // With Shift it moves to the next screen, with Ctrl between desktops.
    if up
        || !WANTED.load(Ordering::Relaxed)
        || !(down(VK_LWIN) || down(VK_RWIN))
        || [VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(down)
        || !in_front()
    {
        return false;
    }
    HELD.set(Some(pressed));
    TELL.with_borrow(|t| t.as_ref().map(|t| t.try_send(arrow)));
    send(&[(NOTHING, false), (NOTHING, true)]);
    true
}

impl Arrow {
    /// Presses it anew, for the system to take.
    pub fn press(self) {
        let key = match self {
            Arrow::Down => VK_DOWN,
            Arrow::Left => VK_LEFT,
            Arrow::Right => VK_RIGHT,
        };
        // Each key by itself, as from a keyboard: at once, the system misses
        // that they belong together.
        std::thread::spawn(move || {
            // A short press is over by now.
            let win = !down(VK_LWIN) && !down(VK_RWIN);
            let keys = [(VK_LWIN, false), (key, false), (key, true), (VK_LWIN, true)];
            for one in if win { &keys[..] } else { &keys[1..3] } {
                send(&[*one]);
                std::thread::sleep(Duration::from_millis(20))
            }
        });
    }
}
