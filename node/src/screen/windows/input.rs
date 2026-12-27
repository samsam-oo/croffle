//! RFB to Windows input. The desktop worker creates a fresh controller only
//! after local consent. The viewer's VoidSymbol is a mode switch, not proof
//! of permission. Older viewers that don't send it remain view-only.

use std::io;

use super::super::rfb::Input;

const TAKEOVER: u32 = 0x00ff_ffff;
const MAX_HELD: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// Windows set 1 make code, with 0xe0 prefix for extended keys.
    Scan(u16),
    Text(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    Key(Key, bool),
    Move(i32, i32),
    Button(u8, bool),
    Wheel { horizontal: bool, delta: i32 },
}

pub(super) struct Controller<F: FnMut(Event) -> io::Result<()>> {
    post: F,
    takeover: bool,
    width: u16,
    height: u16,
    held: Vec<(u32, Key)>,
    mask: u8,
}

impl<F: FnMut(Event) -> io::Result<()>> Controller<F> {
    pub(super) fn new(width: u16, height: u16, post: F) -> Self {
        Self {
            post,
            takeover: false,
            width,
            height,
            held: Vec::new(),
            mask: 0,
        }
    }

    pub(super) fn handle(&mut self, event: Input) -> io::Result<()> {
        match event {
            Input::Key {
                keysym: TAKEOVER,
                down,
            } => {
                self.takeover = down;
                if !down {
                    self.release()?;
                }
                Ok(())
            }
            _ if !self.takeover => Ok(()),
            Input::Key { keysym, down } => self.key(keysym, down),
            Input::Pointer { mask, x, y } => self.pointer(mask, x, y),
        }
    }

    fn key(&mut self, keysym: u32, down: bool) -> io::Result<()> {
        // Release the exact key originally pressed, even if a modifier
        // changed meanwhile. Repeats don't add another key to release.
        if let Some(i) = self.held.iter().position(|&(sym, _)| sym == keysym) {
            (self.post)(Event::Key(self.held[i].1, down))?;
            if !down {
                self.held.remove(i);
            }
        } else if down && self.held.len() < MAX_HELD {
            let shortcut = self
                .held
                .iter()
                .any(|&(sym, _)| matches!(sym, 0xffe3 | 0xffe4 | 0xffe7..=0xffec));
            if let Some(key) = resolve(keysym, shortcut) {
                self.held.push((keysym, key));
                (self.post)(Event::Key(key, true))?;
            }
        }
        Ok(())
    }

    fn pointer(&mut self, mask: u8, x: u16, y: u16) -> io::Result<()> {
        (self.post)(Event::Move(
            absolute(x, self.width),
            absolute(y, self.height),
        ))?;
        for bit in [1, 2, 4] {
            if (self.mask ^ mask) & bit != 0 {
                (self.post)(Event::Button(bit, mask & bit != 0))?;
                self.mask ^= bit;
            }
        }
        // One WHEEL_DELTA per rising edge, even during a drag.
        for (bit, horizontal, delta) in [
            (8, false, 120),
            (16, false, -120),
            (32, true, -120),
            (64, true, 120),
        ] {
            if mask & !self.mask & bit != 0 {
                (self.post)(Event::Wheel { horizontal, delta })?;
            }
        }
        self.mask = mask;
        Ok(())
    }

    fn release(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        for bit in [1, 2, 4] {
            if self.mask & bit != 0 {
                result = result.and((self.post)(Event::Button(bit, false)));
            }
        }
        self.mask = 0;
        while let Some((_, key)) = self.held.pop() {
            result = result.and((self.post)(Event::Key(key, false)));
        }
        result
    }
}

impl<F: FnMut(Event) -> io::Result<()>> Drop for Controller<F> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

/// MOUSEEVENTF_ABSOLUTE without VIRTUALDESK targets the primary display,
/// independently of DPI or the offsets of the other displays.
fn absolute(pixel: u16, length: u16) -> i32 {
    let last = u32::from(length - 1);
    ((u32::from(pixel).min(last) * 65535 + last / 2) / last.max(1)) as i32
}

fn resolve(sym: u32, shortcut: bool) -> Option<Key> {
    let scan = match sym {
        0xff1b => 0x01,          // Escape
        0xff08 => 0x0e,          // Backspace
        0xff09 | 0xfe20 => 0x0f, // Tab
        0xff0d => 0x1c,          // Enter
        0xff8d => 0xe01c,        // keypad Enter
        0xffe1 => 0x2a,          // Shift
        0xffe2 => 0x36,
        0xffe3 => 0x1d, // Control
        0xffe4 => 0xe01d,
        0xffe9 => 0x38, // Alt
        0xffea | 0xfe03 | 0xff7e => 0xe038,
        0xffe7 | 0xffeb => 0xe05b, // Meta / Super
        0xffe8 | 0xffec => 0xe05c,
        0xff67 => 0xe05d,                                // Menu
        0xff50 | 0xff95 => 0xe047,                       // Home
        0xff51 | 0xff96 => 0xe04b,                       // Left
        0xff52 | 0xff97 => 0xe048,                       // Up
        0xff53 | 0xff98 => 0xe04d,                       // Right
        0xff54 | 0xff99 => 0xe050,                       // Down
        0xff55 | 0xff9a => 0xe049,                       // Page Up
        0xff56 | 0xff9b => 0xe051,                       // Page Down
        0xff57 | 0xff9c => 0xe04f,                       // End
        0xff63 | 0xff9e => 0xe052,                       // Insert
        0xffff | 0xff9f => 0xe053,                       // Delete
        0xffbe..=0xffc7 => 0x3b + (sym - 0xffbe) as u16, // F1..F10
        0xffc8 => 0x57,
        0xffc9 => 0x58,
        0xffaa => 0x37, // keypad operators
        0xffab => 0x4e,
        0xffad => 0x4a,
        0xffae => 0x53,
        0xffaf => 0xe035,
        0xffb0..=0xffb9 => return Some(Key::Text(char::from(b'0' + (sym - 0xffb0) as u8))),
        _ => {
            let ch = xkeysym::Keysym::new(sym)
                .key_char()
                .filter(|c| !c.is_control())?;
            if !shortcut {
                return Some(Key::Text(ch));
            }
            // Send shortcuts as physical keys (US positions), never as
            // literal text pasted into the foreground application.
            let ch = u8::try_from(ch.to_ascii_lowercase()).ok()?;
            let i = b"1234567890-=qwertyuiop[]asdfghjkl;'`\\zxcvbnm,./ "
                .iter()
                .position(|&key| key == ch)?;
            match i {
                0..=11 => 0x02 + i as u16,
                12..=23 => 0x10 + (i - 12) as u16,
                24..=35 => 0x1e + (i - 24) as u16,
                36..=46 => 0x2b + (i - 36) as u16,
                _ => 0x39,
            }
        }
    };
    Some(Key::Scan(scan))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(keysym: u32, down: bool) -> Input {
        Input::Key { keysym, down }
    }

    #[test]
    fn preview_ignores_input_and_hand_back_finishes_a_drag_and_chord() -> io::Result<()> {
        let mut events = Vec::new();
        let drag = Input::Pointer {
            x: 1279,
            y: 0,
            mask: 1,
        };
        {
            let mut controller = Controller::new(1280, 720, |event| {
                events.push(event);
                Ok(())
            });
            controller.handle(drag)?;
            controller.handle(key(0xffe3, true))?;
            controller.handle(key(TAKEOVER, true))?;
            controller.handle(key(0xffe3, true))?;
            controller.handle(key(0x63, true))?;
            controller.handle(drag)?;
            controller.handle(key(TAKEOVER, false))?;
            controller.handle(drag)?;
            controller.handle(key(0x61, true))?;
        }
        assert_eq!(
            events,
            [
                Event::Key(Key::Scan(0x1d), true),
                Event::Key(Key::Scan(0x2e), true),
                Event::Move(65535, 0),
                Event::Button(1, true),
                Event::Button(1, false),
                Event::Key(Key::Scan(0x2e), false),
                Event::Key(Key::Scan(0x1d), false)
            ]
        );
        Ok(())
    }

    #[test]
    fn cancel_releases_repeated_keys_and_buttons_even_when_one_release_fails() -> io::Result<()> {
        let mut events = Vec::new();
        {
            let mut controller = Controller::new(1, 1, |event| {
                events.push(event);
                if event == Event::Button(2, false) {
                    return Err(io::Error::other("blocked"));
                }
                Ok(())
            });
            controller.handle(key(TAKEOVER, true))?;
            for _ in 0..2 {
                controller.handle(key(0x0100_d55c, true))?;
                controller.handle(Input::Pointer {
                    x: 0,
                    y: 0,
                    mask: 2 | 4 | 8,
                })?;
            }
        }
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(
                    e,
                    Event::Wheel {
                        horizontal: false,
                        delta: 120
                    }
                ))
                .count(),
            1
        );
        assert!(events.ends_with(&[
            Event::Button(2, false),
            Event::Button(4, false),
            Event::Key(Key::Text('한'), false)
        ]));
        assert_eq!(
            events
                .iter()
                .filter(|&&e| e == Event::Key(Key::Text('한'), false))
                .count(),
            1
        );
        Ok(())
    }

    #[test]
    fn layout_independent_text_and_extended_keys_do_not_alias_shortcuts() {
        assert_eq!(resolve(0x0101_f600, false), Some(Key::Text('\u{1f600}')));
        assert_eq!(resolve(0x41, false), Some(Key::Text('A')));
        assert_eq!(resolve(0x41, true), Some(Key::Scan(0x1e)));
        assert_eq!(resolve(0xff53, false), Some(Key::Scan(0xe04d)));
        assert_eq!(resolve(0xffc9, false), Some(Key::Scan(0x58)));
        assert_eq!(resolve(u32::MAX, false), None);
    }
}
