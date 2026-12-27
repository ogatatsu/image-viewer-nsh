//! Taking the window out of full screen by its strip, as a maximized one
//! comes off the top of the screen: it shrinks under the pointer and goes
//! on being dragged.
//!
//! The strip is no drag region in full screen: the system would move the
//! window by itself there, and leave it in full screen as far as NSH knows,
//! with no window buttons.
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId,
    HTCAPTION, PostMessageW, SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, WM_LBUTTONUP, WM_NCLBUTTONDOWN,
};

/// Where the pointer holds the full screen window.
#[derive(Clone, Copy)]
pub struct Grip {
    window: isize,
    /// How far along its width, from 0 to 1.
    along: f32,
    /// Pixels below its top.
    down: i32,
    at: std::time::Instant,
}

fn held() -> bool {
    // SAFETY: plain queries.
    unsafe {
        // The state is the physical button's.
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(key.0.into()) < 0
    }
}

/// A point as a mouse message has it.
fn packed(at: POINT) -> LPARAM {
    LPARAM(((at.y as u16 as u32) << 16 | at.x as u16 as u32) as i32 as isize)
}

fn pointer_in(window: HWND) -> Option<(POINT, RECT)> {
    let (mut at, mut rect) = (POINT::default(), RECT::default());
    // SAFETY: queries into local structures.
    unsafe {
        GetCursorPos(&mut at).ok()?;
        GetWindowRect(window, &mut rect).ok()?;
    }
    Some((at, rect))
}

impl Grip {
    /// The app's window in front, if the pointer holds it.
    pub fn take() -> Option<Self> {
        let mut process = 0;
        // SAFETY: plain queries; `process` is a local.
        let window = unsafe {
            let window = GetForegroundWindow();
            GetWindowThreadProcessId(window, Some(&mut process));
            window
        };
        if process != std::process::id() || !held() {
            return None;
        }
        let (at, rect) = pointer_in(window)?;
        Some(Self {
            window: window.0 as isize,
            along: (at.x - rect.left) as f32 / (rect.right - rect.left).max(1) as f32,
            down: at.y - rect.top,
            at: std::time::Instant::now(),
        })
    }

    /// Once the window is out of full screen: puts it under the pointer and
    /// has the system drag it on, unless the button is up by now.
    pub fn carry(self) {
        let window = HWND(self.window as *mut _);
        // SAFETY: a plain query.
        let late = u128::from(unsafe { GetDoubleClickTime() });
        if !held() || self.at.elapsed().as_millis() > late {
            return;
        }
        let Some((at, rect)) = pointer_in(window) else { return };
        let left = at.x - (self.along * (rect.right - rect.left) as f32) as i32;
        // SAFETY: calls on the app's own window, which may be gone by now:
        // then they fail.
        unsafe {
            let _ = SetWindowPos(
                window,
                None,
                left,
                at.y - self.down,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            // The press so far was the content's: it ends, and one on the
            // title bar begins, which is how the system starts a move.
            let mut inside = at;
            let _ = ScreenToClient(window, &mut inside);
            let _ = PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), packed(inside));
            let _ = PostMessageW(
                Some(window),
                WM_NCLBUTTONDOWN,
                WPARAM(HTCAPTION as usize),
                packed(at),
            );
        }
    }
}
