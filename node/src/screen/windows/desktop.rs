//! Only the blocking desktop worker touches Win32. No listener, elevated
//! process, clipboard, desktop switch or stored permission is involved.

use std::cell::RefCell;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;
use winsafe::{self as win, HWND, HwKbMouse, KEYBDINPUT, MOUSEINPUT, co, prelude::*};
use xcap::Monitor;

use super::super::rfb::Input;
use super::input::{Controller, Event, Key};
use super::{Frames, Layout, Request};

const PERIOD: Duration = Duration::from_millis(100);
const STOP_ID: i32 = 1;

// A lock or secure desktop must terminate the stream, not pause it until
// unlock. GetCursorPos also requires the calling thread's input desktop.
pub(super) fn interactive() -> bool {
    win::HDESK::OpenInputDesktop(None, false, co::DESKTOP_RIGHTS::READOBJECTS).is_ok()
        && win::GetCursorPos().is_ok()
}

thread_local! {
    // MessageBox runs a modal loop. Its timer is called on this same thread.
    static PROMPT: RefCell<Option<Request>> = const { RefCell::new(None) };
}

extern "system" fn check_prompt(_: HWND, _: co::WM, _: usize, _: u32) {
    let valid = PROMPT.with_borrow(|request| request.as_ref().is_some_and(Request::pending));
    if valid && interactive() {
        return;
    }
    PROMPT.take();
    // End only our own dialog. A late answer is also rejected by approve.
    let _ = win::EnumThreadWindows(win::GetCurrentThreadId(), |window| {
        if window.GetClassName().is_ok_and(|name| name == "#32770") {
            let _ = window.EndDialog(co::DLGID::NO.raw() as isize);
        }
        true
    });
}

pub(super) fn ask(request: &Request) -> bool {
    // xcap uses physical pixels. Set the standalone node's DPI awareness
    // before creating any UI, then check the capture dimensions below.
    static DPI: Once = Once::new();
    DPI.call_once(|| {
        let _ = win::SetProcessDPIAware();
    });
    let Ok(timer) = HWND::NULL.SetTimer(0, 100, Some(check_prompt)) else {
        return false;
    };
    PROMPT.replace(Some(request.clone()));
    let answer = HWND::NULL.MessageBox(
        "Allow this Croffle viewer to see your main display and control your keyboard and mouse?\n\n\
         Only choose Yes if you expect this session. The viewer can act as you.\n\n\
         Press Ctrl+Alt+F8 here or stop the node to end sharing. This request expires in 8 seconds.",
        "Croffle — Share this PC?",
        co::MB::YESNO | co::MB::DEFBUTTON2 | co::MB::ICONWARNING | co::MB::TOPMOST | co::MB::SETFOREGROUND,
    );
    let pending = PROMPT.take().is_some();
    HWND::NULL.KillTimer(timer).is_ok() && pending && answer == Ok(co::DLGID::YES)
}

struct StopKey;

impl Drop for StopKey {
    fn drop(&mut self) {
        let _ = HWND::NULL.UnregisterHotKey(STOP_ID);
    }
}

/// Check the stop key without waiting for another input or frame request.
fn stopped() -> bool {
    let hotkey = co::WM::HOTKEY.raw();
    win::PeekMessage(
        &mut win::MSG::default(),
        None,
        hotkey,
        hotkey,
        co::PM::REMOVE,
    )
}

pub(super) fn share(
    latest: Frames,
    ready: oneshot::Sender<(u16, u16)>,
    events: Receiver<Input>,
) -> Option<()> {
    HWND::NULL
        .RegisterHotKey(
            STOP_ID,
            co::MOD::CONTROL | co::MOD::ALT | co::MOD::NOREPEAT,
            co::VK::F8,
        )
        .ok()?;
    let _stop = StopKey;
    let monitor = Monitor::from_point(0, 0).ok()?;
    let layout = Layout::new(monitor.width().ok()?, monitor.height().ok()?)?;
    let mut controller = Controller::new(layout.width, layout.height, post);
    let mut ready = Some(ready);
    let mut spare = Vec::<Arc<[u8]>>::with_capacity(2);
    let mut next = Instant::now();
    loop {
        if latest.is_closed() || stopped() || !interactive() || !monitor.is_primary().ok()? {
            return None;
        }
        let now = Instant::now();
        if now >= next {
            next = now + PERIOD;
            if dimensions() != layout.source {
                return None;
            }
            let image = monitor.capture_image().ok()?;
            if image.dimensions() != layout.source
                || !monitor.is_primary().ok()?
                || !interactive()
                || latest.is_closed()
                || stopped()
            {
                return None;
            }
            let mut info = win::CURSORINFO::default();
            win::GetCursorInfo(&mut info).ok()?;
            let cursor = if info.flags.has(co::CURSOR::SHOWING) {
                let p = win::GetPhysicalCursorPos().ok()?;
                Some((p.x, p.y))
            } else {
                None
            };
            let mut buffer = match spare.iter_mut().position(|b| Arc::get_mut(b).is_some()) {
                Some(index) => spare.swap_remove(index),
                None => std::iter::repeat_n(
                    0,
                    usize::from(layout.width) * usize::from(layout.height) * 4,
                )
                .collect(),
            };
            layout.render(image.as_raw(), Arc::get_mut(&mut buffer)?, cursor);
            if latest.borrow().as_deref() == Some(buffer.as_ref()) {
                spare.push(buffer);
            } else {
                if let Some(old) = latest.send_replace(Some(buffer)) {
                    if spare.len() == 2 {
                        spare.remove(0);
                    }
                    spare.push(old);
                }
                if let Some(ready) = ready.take() {
                    ready.send((layout.width, layout.height)).ok()?;
                }
            }
        }
        match events.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(event) => {
                // Cancellation wins even over events already in the queue.
                if latest.is_closed()
                    || stopped()
                    || !interactive()
                    || !monitor.is_primary().ok()?
                    || dimensions() != layout.source
                {
                    return None;
                }
                controller.handle(event).ok()?;
            }
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn dimensions() -> (u32, u32) {
    (
        win::GetSystemMetrics(co::SM::CXSCREEN) as u32,
        win::GetSystemMetrics(co::SM::CYSCREEN) as u32,
    )
}

fn post(event: Event) -> io::Result<()> {
    use co::{KEYEVENTF as K, MOUSEEVENTF as M};

    let mouse = |dw_flags, dx, dy, data| {
        HwKbMouse::Mouse(MOUSEINPUT {
            dx,
            dy,
            mouseData: data,
            dwFlags: dw_flags,
            ..Default::default()
        })
    };
    let input = match event {
        Event::Move(x, y) => mouse(M::MOVE | M::ABSOLUTE, x, y, 0),
        Event::Button(bit, down) => {
            let flags = match (bit, down) {
                (1, true) => M::LEFTDOWN,
                (1, false) => M::LEFTUP,
                (2, true) => M::MIDDLEDOWN,
                (2, false) => M::MIDDLEUP,
                (4, true) => M::RIGHTDOWN,
                (4, false) => M::RIGHTUP,
                _ => return Err(io::Error::other("unknown mouse button")),
            };
            mouse(flags, 0, 0, 0)
        }
        Event::Wheel { horizontal, delta } => mouse(
            if horizontal { M::HWHEEL } else { M::WHEEL },
            0,
            0,
            delta as u32,
        ),
        Event::Key(key, down) => {
            let direction = if down { K::NoValue } else { K::KEYUP };
            let keyboard = |scan, flags| {
                HwKbMouse::Kb(KEYBDINPUT {
                    wScan: scan,
                    dwFlags: direction | flags,
                    ..Default::default()
                })
            };
            match key {
                Key::Scan(code) => {
                    let extended = if code & 0xff00 == 0xe000 {
                        K::EXTENDEDKEY
                    } else {
                        K::NoValue
                    };
                    keyboard(code & 0xff, K::SCANCODE | extended)
                }
                Key::Text(ch) => {
                    let mut units = [0; 2];
                    let encoded = ch.encode_utf16(&mut units);
                    let first = keyboard(encoded[0], K::UNICODE);
                    if encoded.len() == 2 {
                        return send(&[first, keyboard(encoded[1], K::UNICODE)]);
                    }
                    first
                }
            }
        }
    };
    send(&[input])
}

fn send(inputs: &[HwKbMouse]) -> io::Result<()> {
    if win::SendInput(inputs).is_ok_and(|count| count as usize == inputs.len()) {
        Ok(())
    } else {
        Err(io::Error::other("Windows refused input"))
    }
}
