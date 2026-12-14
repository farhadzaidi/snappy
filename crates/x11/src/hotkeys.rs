//! Global shortcuts through `XGrabKey` on the root window. Each chord is
//! grabbed once per Caps Lock and Num Lock combination; `BadAccess` means another client
//! holds it, which doubles as the availability probe. A grabbed key's release goes to the
//! grab too, so a shortcut that reports being let go needs nothing more. A held key repeats
//! as presses without releases (`app::detect_key_repeat`), which report nothing until its
//! release.

use std::collections::HashMap;
use std::time::Instant;

use snappy_core::keys::Combo;
use snappy_platform::{HeldShortcuts, HotKeyRequest, KeyRepeat, PlatformEvent};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
use x11rb::wrapper::ConnectionExt as _;

use crate::shared::{Shared, lock};

/// A key as grabbed: keycode and modifier mask without lock bits.
type Grab = (u8, u16);

/// Registered shortcuts by grab, and which of them are down.
#[derive(Debug)]
pub struct HotKeyTable {
    ids: HashMap<Grab, u32>,
    held: HeldShortcuts,
}

impl Default for HotKeyTable {
    fn default() -> Self {
        Self {
            ids: HashMap::new(),
            held: HeldShortcuts::new(KeyRepeat::UntilReleased),
        }
    }
}

impl HotKeyTable {
    /// What a press of `keycode` with `relevant` modifier bits reports: its shortcut's press,
    /// unless that's down already, its key repeating.
    pub fn key_pressed(&mut self, keycode: u8, relevant: u16) -> Option<PlatformEvent> {
        let id = *self.ids.get(&(keycode, relevant))?;
        self.held.pressed(id, Instant::now())
    }

    /// What a release of `keycode` reports: the release of the shortcut down on that key that
    /// reports one, whichever modifiers are still held.
    pub fn key_released(&mut self, keycode: u8) -> Vec<PlatformEvent> {
        let ids: Vec<u32> = self
            .ids
            .iter()
            .filter(|((grabbed, _), _)| *grabbed == keycode)
            .map(|(_, id)| *id)
            .collect();
        ids.into_iter().filter_map(|id| self.held.released(id)).collect()
    }

    fn contains(&self, grab: Grab) -> bool {
        self.ids.contains_key(&grab)
    }
}

/// The keycode and modifier mask for `combo` on this server.
fn resolve(shared: &Shared, combo: &Combo) -> Option<Grab> {
    let keyboard = lock(&shared.keyboard);
    let keycode = keyboard.keymap.keycode_for(&combo.code)?;
    Some((keycode, keyboard.masks.mask(combo.mods)))
}

fn lock_variants(shared: &Shared) -> Vec<u16> {
    lock(&shared.keyboard).masks.lock_variants()
}

/// Grabs every lock variant of `grab`, or none of them.
fn grab(shared: &Shared, (keycode, mask): Grab) -> bool {
    let conn = &shared.conn;
    let root = shared.screen.root;
    let cookies: Vec<_> = lock_variants(shared)
        .into_iter()
        .filter_map(|variant| {
            let modifiers = ModMask::from(mask | variant);
            let cookie = conn
                .grab_key(false, root, modifiers, keycode, GrabMode::ASYNC, GrabMode::ASYNC)
                .ok()?;
            Some((variant, cookie))
        })
        .collect();
    let mut granted = Vec::new();
    let mut refused = false;
    for (variant, cookie) in cookies {
        if cookie.check().is_ok() {
            granted.push(variant);
        } else {
            refused = true;
        }
    }
    if refused {
        for variant in granted {
            ungrab(shared, (keycode, mask | variant));
        }
    }
    let _ = conn.flush();
    !refused
}

fn ungrab(shared: &Shared, (keycode, modifiers): Grab) {
    if let Ok(cookie) = shared
        .conn
        .ungrab_key(keycode, shared.screen.root, ModMask::from(modifiers))
    {
        cookie.ignore_error();
    }
}

/// Replaces every registration with `shortcuts`, forgetting any held. Returns the IDs that
/// couldn't be grabbed.
pub fn register(shared: &Shared, shortcuts: &[HotKeyRequest]) -> Vec<u32> {
    unregister_all(shared);
    let mut table = HotKeyTable::default();
    table.held.register(shortcuts);
    let mut refused = Vec::new();
    for shortcut in shortcuts {
        match resolve(shared, &shortcut.combo) {
            Some(key) if table.contains(key) || grab(shared, key) => {
                table.ids.insert(key, shortcut.id);
            }
            _ => refused.push(shortcut.id),
        }
    }
    *lock(&shared.hotkeys) = table;
    refused
}

pub fn unregister_all(shared: &Shared) {
    let table = std::mem::take(&mut *lock(&shared.hotkeys));
    let variants = lock_variants(shared);
    for (keycode, mask) in table.ids.into_keys() {
        for variant in &variants {
            ungrab(shared, (keycode, mask | variant));
        }
    }
    // A round trip, so other clients find the keys free as soon as this returns.
    let _ = shared.conn.sync();
}

/// Whether `combo` is free: Snappy's own registrations count as free, anything else is
/// probed by grabbing and releasing it.
pub fn is_available(shared: &Shared, combo: &Combo) -> bool {
    let Some(key) = resolve(shared, combo) else {
        return false;
    };
    if lock(&shared.hotkeys).contains(key) {
        return true;
    }
    if !grab(shared, key) {
        return false;
    }
    for variant in lock_variants(shared) {
        ungrab(shared, (key.0, key.1 | variant));
    }
    let _ = shared.conn.sync();
    true
}

#[cfg(test)]
mod tests {
    use snappy_core::keys::{KeyChord, SnappyKey};

    use super::*;

    const FOCUS: u32 = 4;
    const SEND_TO_BACK: u32 = 9;
    const KEY_B: u8 = 56;
    const KEY_J: u8 = 44;
    /// Ctrl, Alt, and Super, as the Snappy key grabs them.
    const SNAPPY: u16 = 4 | 8 | 64;
    const SHIFT: u16 = 1;

    fn table() -> HotKeyTable {
        let combo = |code: &str| KeyChord::snappy(code, []).combo(SnappyKey::DEFAULT);
        let mut table = HotKeyTable::default();
        table.held.register(&[
            HotKeyRequest::new(FOCUS, combo("KeyJ")),
            HotKeyRequest {
                reports_release: true,
                ..HotKeyRequest::new(SEND_TO_BACK, combo("KeyB"))
            },
        ]);
        table.ids.insert((KEY_J, SNAPPY), FOCUS);
        table.ids.insert((KEY_B, SNAPPY), SEND_TO_BACK);
        table
    }

    #[test]
    fn a_held_key_repeating_presses_its_shortcut_once() {
        let mut table = table();
        for (key, id) in [(KEY_J, FOCUS), (KEY_B, SEND_TO_BACK)] {
            assert_eq!(table.key_pressed(key, SNAPPY), Some(PlatformEvent::HotKey(id)));
            assert_eq!(table.key_pressed(key, SNAPPY), None, "{id} repeating");
        }
        assert_eq!(table.key_released(KEY_J), [], "it doesn't report being let go");
        assert_eq!(
            table.key_pressed(KEY_J, SNAPPY),
            Some(PlatformEvent::HotKey(FOCUS))
        );
    }

    #[test]
    fn a_shortcut_is_let_go_with_its_key_whatever_modifiers_came_up_first() {
        let mut table = table();
        table.key_pressed(KEY_B, SNAPPY);
        assert_eq!(table.key_pressed(KEY_B, SHIFT), None, "no shortcut of its own");
        assert_eq!(
            table.key_released(KEY_B),
            [PlatformEvent::HotKeyReleased(SEND_TO_BACK)]
        );
        assert_eq!(table.key_released(KEY_B), [], "once");
        assert_eq!(
            table.key_pressed(KEY_B, SNAPPY),
            Some(PlatformEvent::HotKey(SEND_TO_BACK))
        );
    }
}
