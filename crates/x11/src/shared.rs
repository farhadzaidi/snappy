//! The event connection and the state its users share: the event thread reads from it,
//! the overlay thread draws on it, and the engine thread grabs keys and selects input on
//! it so those events arrive where they are read.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt, EventMask, Window};
use x11rb::rust_connection::RustConnection;

use crate::caps_lock::CapsLockState;
use crate::hotkeys::HotKeyTable;
use crate::input::Monitoring;
use crate::keymap::{Keymap, ModMasks, ModifierKeys};
use crate::xserver::{Atoms, ScreenInfo};

pub struct Shared {
    pub conn: RustConnection,
    pub screen: ScreenInfo,
    pub atoms: Atoms,
    /// An unmapped window that receives the stop request.
    pub control: Window,
    pub xinput: bool,
    pub keyboard: Mutex<Keyboard>,
    pub hotkeys: Mutex<HotKeyTable>,
    pub monitoring: Mutex<Monitoring>,
    pub caps_lock: Mutex<CapsLockState>,
    /// Display IDs to scale factors, from the last display read.
    pub scales: Mutex<HashMap<String, f64>>,
    tracked: Mutex<HashSet<Window>>,
    /// Tracked windows asked to move to another desktop whose move hasn't been seen yet, and
    /// the desktop each is leaving.
    moving_desktops: Mutex<HashMap<Window, Option<u32>>>,
}

/// The keyboard mapping as the server last reported it.
#[derive(Debug, Clone, Default)]
pub struct Keyboard {
    pub keymap: Keymap,
    pub masks: ModMasks,
    pub modifier_keys: ModifierKeys,
}

impl Keyboard {
    pub fn read(conn: &RustConnection) -> Keyboard {
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let keymap = conn
            .get_keyboard_mapping(min, max - min + 1)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| Keymap::new(min, reply.keysyms_per_keycode, reply.keysyms))
            .unwrap_or_default();
        let (masks, modifier_keys) = conn
            .get_modifier_mapping()
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| {
                let per_modifier = usize::from(reply.keycodes_per_modifier());
                (
                    ModMasks::from_mapping(&reply.keycodes, per_modifier, &keymap),
                    ModifierKeys::from_mapping(&reply.keycodes, per_modifier),
                )
            })
            .unwrap_or_default();
        Keyboard {
            keymap,
            masks,
            modifier_keys,
        }
    }
}

impl Shared {
    pub fn new(
        conn: RustConnection,
        screen: ScreenInfo,
        atoms: Atoms,
        control: Window,
        xinput: bool,
    ) -> Shared {
        let keyboard = Keyboard::read(&conn);
        Shared {
            conn,
            screen,
            atoms,
            control,
            xinput,
            keyboard: Mutex::new(keyboard),
            hotkeys: Mutex::new(HotKeyTable::default()),
            monitoring: Mutex::new(Monitoring::default()),
            caps_lock: Mutex::new(CapsLockState::default()),
            scales: Mutex::new(HashMap::new()),
            tracked: Mutex::new(HashSet::new()),
            moving_desktops: Mutex::new(HashMap::new()),
        }
    }

    /// Starts reporting a client's moves, resizes, and remaps (`WindowMoved`).
    pub fn track(&self, window: Window) {
        if lock(&self.tracked).insert(window) {
            self.select(window, EventMask::STRUCTURE_NOTIFY);
        }
    }

    pub fn is_tracked(&self, window: Window) -> bool {
        lock(&self.tracked).contains(&window)
    }

    pub fn untrack(&self, window: Window) {
        lock(&self.tracked).remove(&window);
        lock(&self.moving_desktops).remove(&window);
    }

    /// Reports a tracked window's change of desktop too, until it's seen off `leaving`, the
    /// desktop it's on: the window manager may apply a move to another desktop long after it
    /// was asked, and that's how a hide it applies late shows. Property changes are watched
    /// only meanwhile, since some apps change their windows' properties with every keypress.
    /// Each move must start from where the last one landed: a move asked for before the last
    /// landed would be watched only until that one lands. Hides and shows hold to that, since
    /// they only flip a window between two desktops, and a move to the desktop a window is
    /// on asks for nothing.
    pub fn watch_desktop(&self, window: Window, leaving: Option<u32>) {
        if !self.is_tracked(window) {
            return;
        }
        // Held while selecting, so the event thread's `desktop_seen` can't select in between.
        let mut moving = lock(&self.moving_desktops);
        if moving.insert(window, leaving).is_none() {
            self.select(window, EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE);
        }
    }

    /// Whether the window's move to another desktop is still to be seen.
    pub fn is_moving_desktops(&self, window: Window) -> bool {
        lock(&self.moving_desktops).contains_key(&window)
    }

    /// The window was seen on `desktop`; once that's off the desktop it was leaving, wherever
    /// it went, stops watching its properties. A report of an earlier move, read while the
    /// window is still where it was, doesn't end the watch for a later one.
    pub fn desktop_seen(&self, window: Window, desktop: Option<u32>) {
        let mut moving = lock(&self.moving_desktops);
        if moving.get(&window).is_some_and(|leaving| *leaving != desktop) {
            moving.remove(&window);
            if self.is_tracked(window) {
                self.select(window, EventMask::STRUCTURE_NOTIFY);
            }
        }
    }

    fn select(&self, window: Window, events: EventMask) {
        let events = ChangeWindowAttributesAux::new().event_mask(events);
        if let Ok(cookie) = self.conn.change_window_attributes(window, &events) {
            cookie.ignore_error();
        }
        let _ = self.conn.flush();
    }

    pub fn refresh_keyboard(&self) {
        *lock(&self.keyboard) = Keyboard::read(&self.conn);
    }

    pub fn scale(&self, display: &str) -> f64 {
        lock(&self.scales).get(display).copied().unwrap_or(1.0)
    }
}

/// Locks a mutex, recovering the data if a panicking thread poisoned it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
