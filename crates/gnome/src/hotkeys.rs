//! Following held shortcuts. GNOME Shell reports a shortcut's presses alone; for one that
//! reports being let go, the extension follows each press, numbered, and reports its key
//! coming up and the modifiers held as they change. This decides when it's let go: as its key
//! comes up, or once its modifiers aren't all held, so a hold never outlasts the Snappy key.
//! A chord without modifiers can't be followed that way, so it's let go at once.

use std::collections::HashMap;
use std::time::Instant;

use snappy_platform::{HeldShortcuts, HotKeyRequest, KeyRepeat, PlatformEvent};

use crate::keys::mask_of;

/// What a report about a shortcut comes to: the events for the engine, and the press the
/// extension should stop following, as it numbered it.
#[derive(Debug, Default, PartialEq)]
pub struct Followed {
    pub events: Vec<PlatformEvent>,
    pub stop: Option<u32>,
}

/// The shortcuts that report being let go, with the modifier mask each needs held, and the
/// press the extension follows.
#[derive(Debug)]
pub struct HeldTable {
    /// Grabbed accelerators ignore the key repeating.
    held: HeldShortcuts,
    masks: HashMap<u32, u32>,
    /// The press followed, as the extension numbered it, and its shortcut.
    following: Option<(u32, u32)>,
}

impl Default for HeldTable {
    fn default() -> Self {
        Self {
            held: HeldShortcuts::new(KeyRepeat::Never),
            masks: HashMap::new(),
            following: None,
        }
    }
}

impl HeldTable {
    /// Follow `shortcuts` from now on, forgetting any press followed.
    pub fn register(&mut self, shortcuts: &[HotKeyRequest]) {
        self.held.register(shortcuts);
        self.masks = shortcuts
            .iter()
            .filter(|shortcut| shortcut.reports_release)
            .map(|shortcut| (shortcut.id, mask_of(shortcut.combo.mods)))
            .collect();
        self.following = None;
    }

    /// The extension started over, following nothing.
    pub fn forget_press(&mut self) {
        self.following = None;
    }

    /// Shortcut `id` pressed, with the number the extension gave the press when it follows
    /// it. A press while another is followed means that one's release went unseen; it
    /// stays unreported, so the engine takes the press for a new one.
    pub fn pressed(&mut self, id: u32, press: Option<u32>) -> Followed {
        self.following = None;
        let mut followed = Followed {
            events: self.held.pressed(id, Instant::now()).into_iter().collect(),
            stop: None,
        };
        let Some(press) = press else {
            return followed;
        };
        if !self.held.is_down(id) {
            followed.stop = Some(press);
            return followed;
        }
        self.following = Some((press, id));
        if self.masks.get(&id) == Some(&0) {
            followed.events.extend(self.let_go());
            followed.stop = Some(press);
        }
        followed
    }

    /// The followed press's key came up; the extension has stopped following it.
    pub fn key_up(&mut self, press: u32) -> Followed {
        if self.following.is_some_and(|(followed, _)| followed == press) {
            Followed {
                events: self.let_go(),
                stop: None,
            }
        } else {
            Followed::default()
        }
    }

    /// The modifiers held, `mods`, while the extension follows `press`.
    pub fn modifiers(&mut self, press: u32, mods: u32) -> Followed {
        let Some((_, id)) = self.following.filter(|(followed, _)| *followed == press) else {
            // A press let go already, or never followed here.
            return Followed {
                events: Vec::new(),
                stop: Some(press),
            };
        };
        let mask = self.masks.get(&id).copied().unwrap_or_default();
        if mods & mask == mask {
            return Followed::default();
        }
        Followed {
            events: self.let_go(),
            stop: Some(press),
        }
    }

    fn let_go(&mut self) -> Vec<PlatformEvent> {
        self.following
            .take()
            .and_then(|(_, id)| self.held.released(id))
            .into_iter()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use snappy_core::keys::{Combo, KeyChord, KeyCode, Mods, SnappyKey};

    use super::*;
    use crate::keys::{CONTROL, MOD1, MOD4, SHIFT};

    const FOCUS: u32 = 4;
    const SEND_TO_BACK: u32 = 9;
    const BARE: u32 = 12;
    const SNAPPY: u32 = CONTROL | MOD1 | MOD4;

    fn table() -> HeldTable {
        let snappy = |code: &str| KeyChord::snappy(code, []).combo(SnappyKey::DEFAULT);
        let reporting = |id: u32, combo: Combo| HotKeyRequest {
            reports_release: true,
            ..HotKeyRequest::new(id, combo)
        };
        let mut table = HeldTable::default();
        table.register(&[
            HotKeyRequest::new(FOCUS, snappy("KeyJ")),
            reporting(SEND_TO_BACK, snappy("KeyB")),
            reporting(
                BARE,
                Combo {
                    mods: Mods::NONE,
                    code: KeyCode::new("F9"),
                },
            ),
        ]);
        table
    }

    fn pressed(id: u32) -> Vec<PlatformEvent> {
        vec![PlatformEvent::HotKey(id)]
    }

    fn let_go(id: u32) -> Vec<PlatformEvent> {
        vec![PlatformEvent::HotKeyReleased(id)]
    }

    #[test]
    fn a_followed_press_is_let_go_as_its_key_comes_up() {
        let mut table = table();
        assert_eq!(table.pressed(SEND_TO_BACK, Some(1)).events, pressed(SEND_TO_BACK));
        assert_eq!(table.modifiers(1, SNAPPY), Followed::default());
        assert_eq!(
            table.modifiers(1, SNAPPY | SHIFT),
            Followed::default(),
            "more held"
        );
        assert_eq!(
            table.key_up(1),
            Followed {
                events: let_go(SEND_TO_BACK),
                stop: None
            },
            "the extension stops following as the key comes up"
        );
        assert_eq!(table.key_up(1), Followed::default(), "once");
    }

    #[test]
    fn a_followed_press_is_let_go_once_its_modifiers_arent_all_held() {
        let mut table = table();
        table.pressed(SEND_TO_BACK, Some(1));
        assert_eq!(
            table.modifiers(1, CONTROL | MOD4),
            Followed {
                events: let_go(SEND_TO_BACK),
                stop: Some(1)
            }
        );
        assert_eq!(table.key_up(1), Followed::default(), "its key coming up after");
        assert_eq!(
            table.modifiers(1, 0),
            Followed {
                events: Vec::new(),
                stop: Some(1)
            },
            "a report after says nothing, and stops the extension again"
        );
        assert_eq!(table.pressed(SEND_TO_BACK, Some(2)).events, pressed(SEND_TO_BACK));
    }

    #[test]
    fn a_press_while_another_is_followed_leaves_that_one_unreported() {
        let mut table = table();
        table.pressed(SEND_TO_BACK, Some(1));
        assert_eq!(table.pressed(SEND_TO_BACK, Some(2)).events, pressed(SEND_TO_BACK));
        assert_eq!(table.key_up(1), Followed::default(), "the first press's");
        assert_eq!(table.key_up(2).events, let_go(SEND_TO_BACK));
    }

    #[test]
    fn a_chord_without_modifiers_is_let_go_at_once() {
        let mut table = table();
        assert_eq!(
            table.pressed(BARE, Some(1)),
            Followed {
                events: [pressed(BARE), let_go(BARE)].concat(),
                stop: Some(1)
            }
        );
    }

    #[test]
    fn only_a_shortcut_that_reports_being_let_go_is_followed() {
        let mut table = table();
        assert_eq!(
            table.pressed(FOCUS, None),
            Followed {
                events: pressed(FOCUS),
                stop: None
            }
        );
        assert_eq!(
            table.pressed(FOCUS, Some(1)).stop,
            Some(1),
            "followed by an extension that was told otherwise"
        );
        table.pressed(SEND_TO_BACK, Some(2));
        table.register(&[]);
        assert_eq!(
            table.key_up(2),
            Followed::default(),
            "registering again forgets it"
        );
    }
}
