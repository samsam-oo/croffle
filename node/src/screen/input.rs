//! Takeover input for the built-in macOS desktop: turns RFB pointer and key
//! events into CoreGraphics events posted at the HID level.
//!
//! The mapping is portable and tested everywhere; only [`Controller`] talks
//! to macOS. Posting events needs the Accessibility permission. It is
//! requested the first time a viewer sends input, so a view-only preview
//! never asks; without it, input fails with `PermissionDenied`, which ends
//! the stream, and nothing is posted. Releasing `VoidSymbol` releases every
//! held key and button and needs no permission. Dropping the controller does
//! the same. Nothing here logs: events carry keystrokes.
//!
//! Alt, Super, and Meta are Command; Mode_switch and ISO_Level3_Shift
//! (AltGr) are Option. A viewer on a Mac sends ⌘ as Alt_L or Super_L and ⌥
//! as Mode_switch or ISO_Level3_Shift, as noVNC does, so it reaches both;
//! Alt on a PC keyboard acts as ⌘. Characters are typed as Unicode text,
//! whatever the Mac's keyboard layout. While Command or Control is held they
//! are sent as the US key in that position instead, so shortcuts reach the
//! app.

use std::io;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
    ScrollEventUnit,
};
#[cfg(target_os = "macos")]
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
#[cfg(target_os = "macos")]
use core_graphics::geometry::{CGPoint, CGRect};

use super::rfb::Input;

/// Release of X11 `VoidSymbol`: the viewer leaving takeover, which may not
/// send the releases of the keys it holds.
const RELEASE_ALL: Input = Input::Key {
    down: false,
    keysym: 0x00ff_ffff,
};
/// Keys held at once; further presses are ignored.
const MAX_HELD: usize = 16;
/// Lines scrolled per RFB wheel step.
const SCROLL_LINES: i32 = 3;
/// Longest time between presses of one button that still counts as a
/// double (or triple) click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// Farthest distance, in points on each axis, between presses that still
/// counts as a double click.
const CLICK_SLOP: f64 = 4.0;

/// Event flags (`CGEventFlags` bits) of modifiers and key classes.
mod flag {
    pub(super) const SHIFT: u64 = 0x0002_0000;
    pub(super) const CONTROL: u64 = 0x0004_0000;
    pub(super) const OPTION: u64 = 0x0008_0000;
    pub(super) const COMMAND: u64 = 0x0010_0000;
    /// Keys of the numeric keypad, including the arrows.
    pub(super) const NUMPAD: u64 = 0x0020_0000;
    /// Keys a Mac keyboard reaches with fn: arrows, navigation, F-keys.
    pub(super) const FN: u64 = 0x0080_0000;
}

/// Carbon virtual key codes (`kVK_*`) of keys without a character.
mod vk {
    pub(super) const RETURN: u16 = 0x24;
    pub(super) const TAB: u16 = 0x30;
    pub(super) const DELETE: u16 = 0x33;
    pub(super) const ESCAPE: u16 = 0x35;
    pub(super) const RIGHT_COMMAND: u16 = 0x36;
    pub(super) const COMMAND: u16 = 0x37;
    pub(super) const SHIFT: u16 = 0x38;
    pub(super) const OPTION: u16 = 0x3a;
    pub(super) const CONTROL: u16 = 0x3b;
    pub(super) const RIGHT_SHIFT: u16 = 0x3c;
    pub(super) const RIGHT_OPTION: u16 = 0x3d;
    pub(super) const RIGHT_CONTROL: u16 = 0x3e;
    pub(super) const KEYPAD_DECIMAL: u16 = 0x41;
    pub(super) const KEYPAD_MULTIPLY: u16 = 0x43;
    pub(super) const KEYPAD_PLUS: u16 = 0x45;
    pub(super) const KEYPAD_CLEAR: u16 = 0x47;
    pub(super) const KEYPAD_DIVIDE: u16 = 0x4b;
    pub(super) const KEYPAD_ENTER: u16 = 0x4c;
    pub(super) const KEYPAD_MINUS: u16 = 0x4e;
    pub(super) const KEYPAD_EQUAL: u16 = 0x51;
    /// Keypad 0 to 9.
    pub(super) const KEYPAD_DIGITS: [u16; 10] =
        [0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5b, 0x5c];
    /// F1 to F20.
    pub(super) const FUNCTION: [u16; 20] = [
        0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69, 0x6b, 0x71,
        0x6a, 0x40, 0x4f, 0x50, 0x5a,
    ];
    pub(super) const HELP: u16 = 0x72;
    pub(super) const HOME: u16 = 0x73;
    pub(super) const PAGE_UP: u16 = 0x74;
    pub(super) const FORWARD_DELETE: u16 = 0x75;
    pub(super) const END: u16 = 0x77;
    pub(super) const PAGE_DOWN: u16 = 0x79;
    pub(super) const LEFT: u16 = 0x7b;
    pub(super) const RIGHT: u16 = 0x7c;
    pub(super) const DOWN: u16 = 0x7d;
    pub(super) const UP: u16 = 0x7e;
    /// Carries characters that have no US key. Text events override what
    /// the code types, and Command and Control are dropped from them, so
    /// it never acts as a shortcut.
    pub(super) const TEXT: u16 = 0x00;
}

/// What a keysym does on the Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// A modifier: its key code and the flag it holds down.
    Modifier { code: u16, flag: u64 },
    /// A key without a character, with the class flags a real keyboard
    /// adds to it.
    Special { code: u16, flags: u64 },
    /// A character, with the US key in its position if there is one.
    Char { code: Option<u16>, text: char },
}

/// One keyboard event to post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stroke {
    code: u16,
    down: bool,
    flags: u64,
    /// Text typed instead of what `code` means in the current layout.
    text: Option<char>,
    /// Posted as a modifier change instead of a key press.
    modifier: bool,
}

/// A point in global display coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

/// The captured display in global display coordinates (points).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Left,
    Right,
    Middle,
    Back,
}

/// RFB mask bit of each button, in the priority a drag reports them.
const BUTTONS: [(u8, Button); 4] = [
    (1 << 0, Button::Left),
    (1 << 2, Button::Right),
    (1 << 1, Button::Middle),
    (1 << 7, Button::Back),
];
const WHEEL_UP: u8 = 1 << 3;
const WHEEL_DOWN: u8 = 1 << 4;
const WHEEL_LEFT: u8 = 1 << 5;
const WHEEL_RIGHT: u8 = 1 << 6;
const WHEEL: u8 = WHEEL_UP | WHEEL_DOWN | WHEEL_LEFT | WHEEL_RIGHT;

/// One mouse event to post.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mouse {
    /// The pointer moved, dragging `held` if a button is down.
    Move { at: Point, held: Option<Button> },
    /// A button went down or up; `clicks` is 2 for the second press of a
    /// double click, and the release repeats its press's count.
    Press {
        button: Button,
        down: bool,
        at: Point,
        clicks: i64,
    },
    /// Lines to scroll: positive is up and left.
    Scroll { vertical: i32, horizontal: i32 },
}

/// Destination of events: CoreGraphics on macOS, a recorder in tests.
trait Post {
    /// Succeeds once input may be posted.
    fn allow(&mut self) -> io::Result<()>;
    fn key(&mut self, stroke: Stroke) -> io::Result<()>;
    /// Posts `mouse` with the modifier `flags` currently held.
    fn mouse(&mut self, mouse: Mouse, flags: u64) -> io::Result<()>;
}

/// Keys and buttons of one stream.
#[derive(Debug)]
struct State {
    keyboard: Keyboard,
    pointer: Pointer,
}

impl State {
    fn new(width: u16, height: u16, area: Area) -> Self {
        Self {
            keyboard: Keyboard::default(),
            pointer: Pointer::new(width, height, area),
        }
    }

    fn handle(&mut self, event: Input, now: Instant, post: &mut impl Post) -> io::Result<()> {
        if event == RELEASE_ALL {
            return self.release(post);
        }
        post.allow()?;
        match event {
            Input::Pointer { mask, x, y } => {
                let flags = self.keyboard.modifiers();
                self.pointer.update(mask, x, y, now, flags, post)
            }
            Input::Key { down, keysym } => match self.keyboard.key(down, keysym) {
                Some(stroke) => post.key(stroke),
                None => Ok(()),
            },
        }
    }

    /// Releases every held button, then every held key. Tries all of them
    /// and returns the first error.
    fn release(&mut self, post: &mut impl Post) -> io::Result<()> {
        let buttons = self.pointer.release(self.keyboard.modifiers(), post);
        let keys = self.keyboard.release(post);
        buttons.and(keys)
    }
}

/// Keys held down, in press order, under the keysym that pressed them.
#[derive(Debug, Default)]
struct Keyboard {
    held: Vec<(u32, Key)>,
}

impl Keyboard {
    fn modifiers(&self) -> u64 {
        self.held.iter().fold(0, |flags, (_, key)| match key {
            Key::Modifier { flag, .. } => flags | flag,
            _ => flags,
        })
    }

    /// The stroke for a key event, if the keysym means anything here. A
    /// repeated press posts the held key again; a release of a key that is
    /// not held is ignored.
    fn key(&mut self, down: bool, keysym: u32) -> Option<Stroke> {
        let held = self.held.iter().position(|&(sym, _)| sym == keysym);
        let key = match (down, held) {
            (true, Some(index)) => self.held[index].1,
            (true, None) if self.held.len() < MAX_HELD => {
                let key = resolve(keysym)?;
                self.held.push((keysym, key));
                key
            }
            (true, None) => return None,
            (false, index) => self.held.remove(index?).1,
        };
        Some(self.stroke(key, down))
    }

    /// The event for `key` under the modifiers held now.
    fn stroke(&self, key: Key, down: bool) -> Stroke {
        let modifiers = self.modifiers();
        let shortcut = flag::COMMAND | flag::CONTROL;
        let (code, flags, text) = match key {
            Key::Modifier { code, .. } => (code, modifiers, None),
            Key::Special { code, flags } => (code, modifiers | flags, None),
            Key::Char {
                code: Some(code),
                text,
            } => (code, modifiers, (modifiers & shortcut == 0).then_some(text)),
            Key::Char { code: None, text } => (vk::TEXT, modifiers & !shortcut, Some(text)),
        };
        Stroke {
            code,
            down,
            flags,
            text,
            modifier: matches!(key, Key::Modifier { .. }),
        }
    }

    /// Releases every held key, last pressed first. Tries all of them and
    /// returns the first error.
    fn release(&mut self, post: &mut impl Post) -> io::Result<()> {
        let mut result = Ok(());
        while let Some((_, key)) = self.held.pop() {
            result = result.and(post.key(self.stroke(key, false)));
        }
        result
    }
}

/// What `keysym` does, or `None` for keysyms ignored here, such as Caps
/// Lock: the keysyms of letters already carry their case.
fn resolve(keysym: u32) -> Option<Key> {
    let modifier = |code, flag| Some(Key::Modifier { code, flag });
    let special = |code, flags| Some(Key::Special { code, flags });
    let arrow = flag::FN | flag::NUMPAD;
    match keysym {
        0xffe1 => modifier(vk::SHIFT, flag::SHIFT),
        0xffe2 => modifier(vk::RIGHT_SHIFT, flag::SHIFT),
        0xffe3 => modifier(vk::CONTROL, flag::CONTROL),
        0xffe4 => modifier(vk::RIGHT_CONTROL, flag::CONTROL),
        // Meta_L, Alt_L, Super_L
        0xffe7 | 0xffe9 | 0xffeb => modifier(vk::COMMAND, flag::COMMAND),
        // Meta_R, Alt_R, Super_R
        0xffe8 | 0xffea | 0xffec => modifier(vk::RIGHT_COMMAND, flag::COMMAND),
        0xff7e => modifier(vk::OPTION, flag::OPTION),
        // ISO_Level3_Shift (AltGr)
        0xfe03 => modifier(vk::RIGHT_OPTION, flag::OPTION),
        0xff08 => special(vk::DELETE, 0),
        // Tab, ISO_Left_Tab
        0xff09 | 0xfe20 => special(vk::TAB, 0),
        0xff0d => special(vk::RETURN, 0),
        0xff1b => special(vk::ESCAPE, 0),
        0xff0b => special(vk::KEYPAD_CLEAR, flag::NUMPAD),
        // Delete, KP_Delete
        0xffff | 0xff9f => special(vk::FORWARD_DELETE, flag::FN),
        0xff6a => special(vk::HELP, flag::FN),
        // Each navigation key and its keypad twin.
        0xff50 | 0xff95 => special(vk::HOME, flag::FN),
        0xff51 | 0xff96 => special(vk::LEFT, arrow),
        0xff52 | 0xff97 => special(vk::UP, arrow),
        0xff53 | 0xff98 => special(vk::RIGHT, arrow),
        0xff54 | 0xff99 => special(vk::DOWN, arrow),
        0xff55 | 0xff9a => special(vk::PAGE_UP, flag::FN),
        0xff56 | 0xff9b => special(vk::PAGE_DOWN, flag::FN),
        0xff57 | 0xff9c => special(vk::END, flag::FN),
        // Print, Scroll_Lock, and Pause sit where F13 to F15 do on Macs.
        0xff61 => special(vk::FUNCTION[12], flag::FN),
        0xff14 => special(vk::FUNCTION[13], flag::FN),
        0xff13 => special(vk::FUNCTION[14], flag::FN),
        0xffbe..=0xffd1 => special(vk::FUNCTION[index(keysym - 0xffbe)], flag::FN),
        0xff8d => special(vk::KEYPAD_ENTER, flag::NUMPAD),
        0xffaa => special(vk::KEYPAD_MULTIPLY, flag::NUMPAD),
        0xffab => special(vk::KEYPAD_PLUS, flag::NUMPAD),
        0xffad => special(vk::KEYPAD_MINUS, flag::NUMPAD),
        0xffae => special(vk::KEYPAD_DECIMAL, flag::NUMPAD),
        0xffaf => special(vk::KEYPAD_DIVIDE, flag::NUMPAD),
        0xffb0..=0xffb9 => special(vk::KEYPAD_DIGITS[index(keysym - 0xffb0)], flag::NUMPAD),
        0xffbd => special(vk::KEYPAD_EQUAL, flag::NUMPAD),
        _ => character(keysym).map(|text| Key::Char {
            code: us_key(text),
            text,
        }),
    }
}

/// An offset into a key table, which never exceeds its length.
fn index(offset: u32) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// The printable character a keysym types: Latin-1, the Unicode range, or
/// a legacy keysym such as those noVNC sends for Cyrillic or Greek.
fn character(keysym: u32) -> Option<char> {
    xkeysym::Keysym::new(keysym)
        .key_char()
        .filter(|text| !text.is_control())
}

/// The key that types `text` on a US keyboard, with or without Shift.
fn us_key(text: char) -> Option<u16> {
    Some(match text.to_ascii_lowercase() {
        'a' => 0x00,
        's' => 0x01,
        'd' => 0x02,
        'f' => 0x03,
        'h' => 0x04,
        'g' => 0x05,
        'z' => 0x06,
        'x' => 0x07,
        'c' => 0x08,
        'v' => 0x09,
        'b' => 0x0b,
        'q' => 0x0c,
        'w' => 0x0d,
        'e' => 0x0e,
        'r' => 0x0f,
        'y' => 0x10,
        't' => 0x11,
        '1' | '!' => 0x12,
        '2' | '@' => 0x13,
        '3' | '#' => 0x14,
        '4' | '$' => 0x15,
        '6' | '^' => 0x16,
        '5' | '%' => 0x17,
        '=' | '+' => 0x18,
        '9' | '(' => 0x19,
        '7' | '&' => 0x1a,
        '-' | '_' => 0x1b,
        '8' | '*' => 0x1c,
        '0' | ')' => 0x1d,
        ']' | '}' => 0x1e,
        'o' => 0x1f,
        'u' => 0x20,
        '[' | '{' => 0x21,
        'i' => 0x22,
        'p' => 0x23,
        'l' => 0x25,
        'j' => 0x26,
        '\'' | '"' => 0x27,
        'k' => 0x28,
        ';' | ':' => 0x29,
        '\\' | '|' => 0x2a,
        ',' | '<' => 0x2b,
        '/' | '?' => 0x2c,
        'n' => 0x2d,
        'm' => 0x2e,
        '.' | '>' => 0x2f,
        ' ' => 0x31,
        '`' | '~' => 0x32,
        _ => return None,
    })
}

/// The last button press, to count double clicks.
#[derive(Debug, Clone, Copy)]
struct Click {
    button: Button,
    at: Point,
    time: Instant,
    count: i64,
}

/// Pointer position and the buttons and wheel bits held down.
#[derive(Debug)]
struct Pointer {
    width: u16,
    height: u16,
    area: Area,
    buttons: u8,
    wheel: u8,
    at: Option<Point>,
    last: Option<Click>,
}

impl Pointer {
    fn new(width: u16, height: u16, area: Area) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            area,
            buttons: 0,
            wheel: 0,
            at: None,
            last: None,
        }
    }

    /// The centre of framebuffer pixel (`x`, `y`) on the display, clamped
    /// to the framebuffer.
    fn scale(&self, x: u16, y: u16) -> Point {
        let along = |value: u16, size: u16, origin: f64, extent: f64| {
            origin + (f64::from(value.min(size - 1)) + 0.5) * extent / f64::from(size)
        };
        Point {
            x: along(x, self.width, self.area.x, self.area.width),
            y: along(y, self.height, self.area.y, self.area.height),
        }
    }

    /// Posts the move, releases, presses, and wheel steps of one RFB
    /// pointer event, in that order.
    fn update(
        &mut self,
        mask: u8,
        x: u16,
        y: u16,
        now: Instant,
        flags: u64,
        post: &mut impl Post,
    ) -> io::Result<()> {
        let at = self.scale(x, y);
        if self.at != Some(at) {
            self.at = Some(at);
            let held = self.held();
            post.mouse(Mouse::Move { at, held }, flags)?;
        }
        for (bit, button) in BUTTONS {
            if self.buttons & bit != 0 && mask & bit == 0 {
                self.buttons &= !bit;
                post.mouse(self.up(button, at), flags)?;
            }
        }
        for (bit, button) in BUTTONS {
            if self.buttons & bit == 0 && mask & bit != 0 {
                let clicks = self.click(button, at, now);
                post.mouse(
                    Mouse::Press {
                        button,
                        down: true,
                        at,
                        clicks,
                    },
                    flags,
                )?;
                self.buttons |= bit;
            }
        }
        // A wheel step is a press of its bit; holding it scrolls once.
        let started = mask & !self.wheel & WHEEL;
        self.wheel = mask & WHEEL;
        let step = |plus: u8, minus: u8| {
            (i32::from(started & plus != 0) - i32::from(started & minus != 0)) * SCROLL_LINES
        };
        let (vertical, horizontal) = (step(WHEEL_UP, WHEEL_DOWN), step(WHEEL_LEFT, WHEEL_RIGHT));
        if vertical != 0 || horizontal != 0 {
            post.mouse(
                Mouse::Scroll {
                    vertical,
                    horizontal,
                },
                flags,
            )?;
        }
        Ok(())
    }

    /// The button a move drags, if any is held.
    fn held(&self) -> Option<Button> {
        BUTTONS
            .into_iter()
            .find(|&(bit, _)| self.buttons & bit != 0)
            .map(|(_, button)| button)
    }

    /// The click count of a press of `button` at `at`, recorded for the next.
    fn click(&mut self, button: Button, at: Point, now: Instant) -> i64 {
        let count = match self.last {
            Some(last)
                if last.button == button
                    && now.saturating_duration_since(last.time) <= DOUBLE_CLICK
                    && (last.at.x - at.x).abs() <= CLICK_SLOP
                    && (last.at.y - at.y).abs() <= CLICK_SLOP =>
            {
                last.count + 1
            }
            _ => 1,
        };
        self.last = Some(Click {
            button,
            at,
            time: now,
            count,
        });
        count
    }

    fn up(&self, button: Button, at: Point) -> Mouse {
        let clicks = self
            .last
            .filter(|last| last.button == button)
            .map_or(1, |last| last.count);
        Mouse::Press {
            button,
            down: false,
            at,
            clicks,
        }
    }

    /// Releases every held button where the pointer is. Tries all of them
    /// and returns the first error.
    fn release(&mut self, flags: u64, post: &mut impl Post) -> io::Result<()> {
        let mut result = Ok(());
        // A button is only held after a press, which placed the pointer.
        let Some(at) = self.at else {
            return result;
        };
        for (bit, button) in BUTTONS {
            if self.buttons & bit != 0 {
                self.buttons &= !bit;
                result = result.and(post.mouse(self.up(button, at), flags));
            }
        }
        result
    }
}

/// Posts takeover input to the primary display; see the module
/// documentation.
#[cfg(target_os = "macos")]
pub(super) struct Controller {
    state: State,
    quartz: Quartz,
}

#[cfg(target_os = "macos")]
impl Controller {
    /// Controller for a `width` by `height` framebuffer showing the display
    /// at `bounds`, in global display coordinates.
    pub(super) fn new(width: u16, height: u16, bounds: CGRect) -> Self {
        let area = Area {
            x: bounds.origin.x,
            y: bounds.origin.y,
            width: bounds.size.width,
            height: bounds.size.height,
        };
        Self {
            state: State::new(width, height, area),
            quartz: Quartz::default(),
        }
    }

    pub(super) fn handle(&mut self, event: Input) -> io::Result<()> {
        self.state.handle(event, Instant::now(), &mut self.quartz)
    }
}

#[cfg(target_os = "macos")]
impl Drop for Controller {
    fn drop(&mut self) {
        // Nothing is left to report an error to; every release was tried.
        let _ = self.state.release(&mut self.quartz);
    }
}

/// Posts to the HID event stream, once Accessibility allows it.
#[cfg(target_os = "macos")]
#[derive(Debug, Default)]
struct Quartz {
    asked: bool,
    trusted: bool,
}

#[cfg(target_os = "macos")]
impl Post for Quartz {
    fn allow(&mut self) -> io::Result<()> {
        use macos_accessibility_client::accessibility;

        if !self.trusted {
            // Prompt once per stream; the system shows its dialog only once
            // per process anyway.
            self.trusted = if self.asked {
                accessibility::application_is_trusted()
            } else {
                self.asked = true;
                accessibility::application_is_trusted_with_prompt()
            };
        }
        if self.trusted {
            return Ok(());
        }
        // Fixed wording for the operator; never the input itself.
        eprintln!(
            "croffle-node: Accessibility is not allowed, so the viewer cannot control \
             this Mac; allow it for the app that runs croffle-node in System Settings > \
             Privacy & Security > Accessibility, then take over again"
        );
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Accessibility is not allowed",
        ))
    }

    fn key(&mut self, stroke: Stroke) -> io::Result<()> {
        let event = CGEvent::new_keyboard_event(source()?, stroke.code, stroke.down)
            .map_err(|()| unavailable())?;
        if stroke.modifier {
            event.set_type(CGEventType::FlagsChanged);
        }
        event.set_flags(CGEventFlags::from_bits_retain(stroke.flags));
        if let Some(text) = stroke.text {
            let mut units = [0; 2];
            event.set_string_from_utf16_unchecked(text.encode_utf16(&mut units));
        }
        event.post(CGEventTapLocation::HID);
        Ok(())
    }

    fn mouse(&mut self, mouse: Mouse, flags: u64) -> io::Result<()> {
        let event = match mouse {
            Mouse::Move { at, held } => {
                let kind = match held {
                    None => CGEventType::MouseMoved,
                    Some(Button::Left) => CGEventType::LeftMouseDragged,
                    Some(Button::Right) => CGEventType::RightMouseDragged,
                    Some(Button::Middle | Button::Back) => CGEventType::OtherMouseDragged,
                };
                pointer_event(kind, at, held.unwrap_or(Button::Left))?
            }
            Mouse::Press {
                button,
                down,
                at,
                clicks,
            } => {
                let kind = match (button, down) {
                    (Button::Left, true) => CGEventType::LeftMouseDown,
                    (Button::Left, false) => CGEventType::LeftMouseUp,
                    (Button::Right, true) => CGEventType::RightMouseDown,
                    (Button::Right, false) => CGEventType::RightMouseUp,
                    (Button::Middle | Button::Back, true) => CGEventType::OtherMouseDown,
                    (Button::Middle | Button::Back, false) => CGEventType::OtherMouseUp,
                };
                let event = pointer_event(kind, at, button)?;
                event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, clicks);
                event
            }
            Mouse::Scroll {
                vertical,
                horizontal,
            } => CGEvent::new_scroll_event(
                source()?,
                ScrollEventUnit::LINE,
                2,
                vertical,
                horizontal,
                0,
            )
            .map_err(|()| unavailable())?,
        };
        event.set_flags(CGEventFlags::from_bits_retain(flags));
        event.post(CGEventTapLocation::HID);
        Ok(())
    }
}

/// A mouse event of `kind` for `button` at `at`.
#[cfg(target_os = "macos")]
fn pointer_event(kind: CGEventType, at: Point, button: Button) -> io::Result<CGEvent> {
    let (base, number) = match button {
        Button::Left => (CGMouseButton::Left, 0),
        Button::Right => (CGMouseButton::Right, 1),
        Button::Middle => (CGMouseButton::Center, 2),
        Button::Back => (CGMouseButton::Center, 3),
    };
    let event = CGEvent::new_mouse_event(source()?, kind, CGPoint::new(at.x, at.y), base)
        .map_err(|()| unavailable())?;
    event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, number);
    Ok(event)
}

/// A fresh event source; sources are not `Send`, so none is kept.
#[cfg(target_os = "macos")]
fn source() -> io::Result<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState).map_err(|()| unavailable())
}

#[cfg(target_os = "macos")]
fn unavailable() -> io::Error {
    io::Error::other("macOS refused to create an input event")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT_L: u32 = 0xffe1;
    const CONTROL_L: u32 = 0xffe3;
    const ALT_L: u32 = 0xffe9;
    const SUPER_L: u32 = 0xffeb;
    const MODE_SWITCH: u32 = 0xff7e;
    const CAPS_LOCK: u32 = 0xffe5;
    const LEFT: u8 = 1 << 0;
    const MIDDLE: u8 = 1 << 1;
    const RIGHT: u8 = 1 << 2;
    const BACK: u8 = 1 << 7;
    const DISPLAY: Area = Area {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };

    /// Records what would be posted; Accessibility is granted or not.
    #[derive(Debug, Default)]
    struct Recorder {
        trusted: bool,
        asked: usize,
        keys: Vec<Stroke>,
        mice: Vec<(Mouse, u64)>,
    }

    impl Recorder {
        fn trusted() -> Self {
            Self {
                trusted: true,
                ..Self::default()
            }
        }
    }

    impl Post for Recorder {
        fn allow(&mut self) -> io::Result<()> {
            self.asked += 1;
            if self.trusted {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        }

        fn key(&mut self, stroke: Stroke) -> io::Result<()> {
            self.keys.push(stroke);
            Ok(())
        }

        fn mouse(&mut self, mouse: Mouse, flags: u64) -> io::Result<()> {
            self.mice.push((mouse, flags));
            Ok(())
        }
    }

    fn key(down: bool, keysym: u32) -> Input {
        Input::Key { down, keysym }
    }

    fn pointer(mask: u8, x: u16, y: u16) -> Input {
        Input::Pointer { mask, x, y }
    }

    fn stroke(code: u16, down: bool, flags: u64, text: Option<char>) -> Stroke {
        Stroke {
            code,
            down,
            flags,
            text,
            modifier: false,
        }
    }

    /// Runs `events` one millisecond apart against a 1280x800 framebuffer
    /// of [`DISPLAY`].
    fn run(events: &[Input]) -> Recorder {
        let mut state = State::new(1280, 800, DISPLAY);
        let mut post = Recorder::trusted();
        let start = Instant::now();
        for (n, event) in (0..).zip(events) {
            state
                .handle(*event, start + Duration::from_millis(n), &mut post)
                .expect("posted");
        }
        post
    }

    fn presses(post: &Recorder) -> Vec<(Button, bool, i64)> {
        post.mice
            .iter()
            .filter_map(|(mouse, _)| match *mouse {
                Mouse::Press {
                    button,
                    down,
                    clicks,
                    ..
                } => Some((button, down, clicks)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn characters_come_from_latin1_unicode_and_legacy_keysyms() {
        for (keysym, expected) in [
            (0x61, 'a'),
            (0x41, 'A'),
            (0x7e, '~'),
            (0xe9, 'é'),
            (0x06c1, 'а'),
            (0x07c1, 'Α'),
            (0x20ac, '€'),
            (0x0100_ac00, '가'),
            (0x0101_f600, '😀'),
        ] {
            assert_eq!(character(keysym), Some(expected), "{keysym:#x}");
        }
        // Control characters, including those of BackSpace and Escape, are
        // not text.
        for ignored in [0x1f, 0x7f, 0x0100_0007, 0xff08, 0xff1b, 0x00ff_ffff] {
            assert_eq!(character(ignored), None, "{ignored:#x}");
        }
    }

    #[test]
    fn keys_map_to_mac_keys_by_us_position() {
        let char_key = |code, text| Some(Key::Char { code, text });
        assert_eq!(resolve(0x61), char_key(Some(0x00), 'a'));
        assert_eq!(resolve(0x41), char_key(Some(0x00), 'A'));
        assert_eq!(resolve(0x21), char_key(Some(0x12), '!'));
        assert_eq!(resolve(0x3f), char_key(Some(0x2c), '?'));
        assert_eq!(resolve(0x20), char_key(Some(0x31), ' '));
        assert_eq!(resolve(0xe9), char_key(None, 'é'));
        let special = |code, flags| Some(Key::Special { code, flags });
        assert_eq!(resolve(0xff0d), special(vk::RETURN, 0));
        assert_eq!(resolve(0xff08), special(vk::DELETE, 0));
        assert_eq!(resolve(0xffff), special(vk::FORWARD_DELETE, flag::FN));
        assert_eq!(resolve(0xff51), special(vk::LEFT, flag::FN | flag::NUMPAD));
        assert_eq!(resolve(0xffbe), special(0x7a, flag::FN), "F1");
        assert_eq!(resolve(0xffc9), special(0x6f, flag::FN), "F12");
        assert_eq!(resolve(0xffd1), special(0x5a, flag::FN), "F20");
        assert_eq!(resolve(0xffb0), special(0x52, flag::NUMPAD), "KP_0");
        assert_eq!(resolve(0xffb9), special(0x5c, flag::NUMPAD), "KP_9");
        for ignored in [CAPS_LOCK, 0xffd2, 0xff67, 0x00ff_ffff] {
            assert_eq!(resolve(ignored), None, "{ignored:#x}");
        }
    }

    #[test]
    fn mac_and_pc_viewers_reach_command_and_option() {
        let modifier = |code, flag| Some(Key::Modifier { code, flag });
        assert_eq!(resolve(SHIFT_L), modifier(vk::SHIFT, flag::SHIFT));
        assert_eq!(resolve(CONTROL_L), modifier(vk::CONTROL, flag::CONTROL));
        // noVNC on a Mac: ⌘ is Alt_L or Super_L, ⌥ is Mode_switch or AltGr.
        assert_eq!(resolve(ALT_L), modifier(vk::COMMAND, flag::COMMAND));
        assert_eq!(resolve(SUPER_L), modifier(vk::COMMAND, flag::COMMAND));
        assert_eq!(resolve(MODE_SWITCH), modifier(vk::OPTION, flag::OPTION));
        assert_eq!(resolve(0xfe03), modifier(vk::RIGHT_OPTION, flag::OPTION));
        assert_eq!(
            resolve(0xffe7),
            modifier(vk::COMMAND, flag::COMMAND),
            "Meta_L"
        );
        assert_eq!(resolve(0xffec), modifier(vk::RIGHT_COMMAND, flag::COMMAND));
    }

    #[test]
    fn text_is_typed_as_unicode_and_shortcuts_as_keys() {
        let post = run(&[
            key(true, SHIFT_L),
            key(true, 0x41),
            key(false, 0x41),
            key(false, SHIFT_L),
            key(true, ALT_L),
            key(true, 0x63),
            key(false, 0x63),
            key(true, 0xe9),
            key(false, 0xe9),
            key(false, ALT_L),
        ]);
        let shift = |down, flags| Stroke {
            modifier: true,
            ..stroke(vk::SHIFT, down, flags, None)
        };
        let command = |down, flags| Stroke {
            modifier: true,
            ..stroke(vk::COMMAND, down, flags, None)
        };
        assert_eq!(
            post.keys,
            [
                shift(true, flag::SHIFT),
                stroke(0x00, true, flag::SHIFT, Some('A')),
                stroke(0x00, false, flag::SHIFT, Some('A')),
                shift(false, 0),
                command(true, flag::COMMAND),
                // ⌘C reaches the app as a shortcut, not as text.
                stroke(0x08, true, flag::COMMAND, None),
                stroke(0x08, false, flag::COMMAND, None),
                // Without a US key, a character stays text and never
                // becomes ⌘A through the code that carries it.
                stroke(vk::TEXT, true, 0, Some('é')),
                stroke(vk::TEXT, false, 0, Some('é')),
                command(false, 0),
            ]
        );
    }

    #[test]
    fn repeats_and_stray_releases_are_safe() {
        let post = run(&[
            key(false, 0x61),
            key(true, 0x61),
            key(true, 0x61),
            key(false, 0x61),
            key(false, 0x61),
            key(true, CAPS_LOCK),
            key(false, CAPS_LOCK),
        ]);
        let a = |down| stroke(0x00, down, 0, Some('a'));
        assert_eq!(post.keys, [a(true), a(true), a(false)]);
    }

    #[test]
    fn held_keys_are_capped() {
        let mut keyboard = Keyboard::default();
        for keysym in 0x0100_4e00..0x0100_4e00 + 32 {
            keyboard.key(true, keysym);
        }
        assert_eq!(keyboard.held.len(), MAX_HELD);
        assert_eq!(keyboard.key(true, 0x61), None, "full");
        assert!(
            keyboard.key(false, 0x0100_4e00).is_some(),
            "held keys release"
        );
    }

    #[test]
    fn pointer_is_scaled_to_pixel_centres_and_clamped() {
        let pointer = Pointer::new(1280, 800, DISPLAY);
        assert_eq!(
            pointer.scale(0, 0),
            Point {
                x: 0.5625,
                y: 0.5625
            }
        );
        let corner = Point {
            x: 1440.0 - 0.5625,
            y: 900.0 - 0.5625,
        };
        assert_eq!(pointer.scale(1279, 799), corner);
        assert_eq!(pointer.scale(u16::MAX, u16::MAX), corner);

        let offset = Area {
            x: -100.0,
            y: 50.0,
            width: 10.0,
            height: 10.0,
        };
        assert_eq!(
            Pointer::new(10, 10, offset).scale(0, 9),
            Point { x: -99.5, y: 59.5 }
        );
        // An empty framebuffer still maps inside the display.
        assert_eq!(
            Pointer::new(0, 0, offset).scale(3, 3),
            Point { x: -95.0, y: 55.0 }
        );
    }

    #[test]
    fn moves_with_a_button_held_drag_it() {
        let post = run(&[
            pointer(0, 10, 10),
            pointer(LEFT, 10, 10),
            pointer(LEFT, 20, 10),
            pointer(0, 30, 10),
            pointer(0, 30, 10),
        ]);
        let moves: Vec<_> = post
            .mice
            .iter()
            .filter_map(|(mouse, _)| match *mouse {
                Mouse::Move { held, .. } => Some(held),
                _ => None,
            })
            .collect();
        // The release at a new spot drags there first.
        assert_eq!(moves, [None, Some(Button::Left), Some(Button::Left)]);
        assert_eq!(
            presses(&post),
            [(Button::Left, true, 1), (Button::Left, false, 1)]
        );
        assert_eq!(post.mice.len(), 5, "an unchanged event posts nothing");
    }

    #[test]
    fn quick_presses_in_place_count_as_double_clicks() {
        let post = run(&[
            pointer(LEFT, 10, 10),
            pointer(0, 10, 10),
            pointer(LEFT, 11, 10),
            pointer(0, 11, 10),
            pointer(LEFT, 11, 10),
            pointer(0, 11, 10),
            // Another button, or far away, starts over.
            pointer(RIGHT, 11, 10),
            pointer(0, 11, 10),
            pointer(LEFT, 200, 10),
            pointer(0, 200, 10),
        ]);
        let (left, right) = (Button::Left, Button::Right);
        assert_eq!(
            presses(&post),
            [
                (left, true, 1),
                (left, false, 1),
                (left, true, 2),
                (left, false, 2),
                (left, true, 3),
                (left, false, 3),
                (right, true, 1),
                (right, false, 1),
                (left, true, 1),
                (left, false, 1),
            ]
        );
    }

    #[test]
    fn slow_presses_are_single_clicks() {
        let mut pointer = Pointer::new(100, 100, DISPLAY);
        let start = Instant::now();
        assert_eq!(
            pointer.click(Button::Left, Point { x: 1.0, y: 1.0 }, start),
            1
        );
        let late = start + DOUBLE_CLICK + Duration::from_millis(1);
        assert_eq!(
            pointer.click(Button::Left, Point { x: 1.0, y: 1.0 }, late),
            1
        );
    }

    #[test]
    fn every_button_bit_maps_to_its_button() {
        let post = run(&[pointer(MIDDLE | BACK, 0, 0), pointer(RIGHT, 0, 0)]);
        assert_eq!(
            presses(&post),
            [
                (Button::Middle, true, 1),
                (Button::Back, true, 1),
                (Button::Middle, false, 1),
                (Button::Back, false, 1),
                (Button::Right, true, 1),
            ]
        );
    }

    #[test]
    fn each_wheel_press_scrolls_once() {
        let post = run(&[
            pointer(WHEEL_UP, 5, 5),
            pointer(WHEEL_UP, 5, 5),
            pointer(0, 5, 5),
            pointer(WHEEL_DOWN | WHEEL_RIGHT, 5, 5),
            pointer(WHEEL_UP | WHEEL_DOWN, 5, 5),
            pointer(WHEEL_LEFT, 5, 5),
        ]);
        let scrolls: Vec<_> = post
            .mice
            .iter()
            .filter_map(|(mouse, _)| match *mouse {
                Mouse::Scroll {
                    vertical,
                    horizontal,
                } => Some((vertical, horizontal)),
                _ => None,
            })
            .collect();
        assert_eq!(
            scrolls,
            [
                (SCROLL_LINES, 0),
                (-SCROLL_LINES, -SCROLL_LINES),
                (SCROLL_LINES, 0),
                (0, SCROLL_LINES),
            ]
        );
    }

    #[test]
    fn mouse_events_carry_held_modifiers() {
        let post = run(&[key(true, SHIFT_L), pointer(LEFT, 0, 0)]);
        assert!(post.mice.iter().all(|&(_, flags)| flags == flag::SHIFT));
    }

    #[test]
    fn void_symbol_release_lets_go_of_everything_without_asking() {
        let mut state = State::new(100, 100, DISPLAY);
        let mut post = Recorder::trusted();
        let now = Instant::now();
        for event in [key(true, SHIFT_L), key(true, 0x61), pointer(LEFT, 5, 5)] {
            state.handle(event, now, &mut post).expect("posted");
        }
        post.keys.clear();
        post.mice.clear();
        post.asked = 0;
        post.trusted = false;

        state.handle(RELEASE_ALL, now, &mut post).expect("released");
        assert_eq!(post.asked, 0, "no permission needed to let go");
        assert!(matches!(
            post.mice[..],
            [(
                Mouse::Press {
                    button: Button::Left,
                    down: false,
                    ..
                },
                flag::SHIFT
            )]
        ));
        let shift_up = Stroke {
            modifier: true,
            ..stroke(vk::SHIFT, false, 0, None)
        };
        assert_eq!(
            post.keys,
            [stroke(0x00, false, flag::SHIFT, Some('a')), shift_up]
        );

        // Nothing is held any more; a second release posts nothing.
        post.keys.clear();
        post.mice.clear();
        state.handle(RELEASE_ALL, now, &mut post).expect("released");
        assert!(post.keys.is_empty() && post.mice.is_empty());
    }

    #[test]
    fn input_without_permission_fails_and_posts_nothing() {
        let mut state = State::new(100, 100, DISPLAY);
        let mut post = Recorder::default();
        for event in [pointer(LEFT, 5, 5), key(true, 0x61)] {
            let error = state
                .handle(event, Instant::now(), &mut post)
                .expect_err("denied");
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        }
        assert!(post.keys.is_empty() && post.mice.is_empty());
        assert!(state.keyboard.held.is_empty() && state.pointer.buttons == 0);
    }
}
