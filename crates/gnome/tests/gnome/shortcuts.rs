//! Registering shortcuts, which chords GNOME leaves free, and presses arriving as hotkeys.

use snappy_core::geometry::Point;
use snappy_core::keys::{KeyChord, Modifier, Os, SnappyKey};
use snappy_core::settings::{Settings, Workspace};
use snappy_linux::key_codes;
use snappy_platform::{HotKeyRequest, HotKeys, PlatformEvent};

use crate::support::{Shell, shell};

/// The shortcut presses and releases among the events that arrive next.
fn shortcut_events(shell: &Shell) -> Vec<PlatformEvent> {
    shell
        .drain()
        .into_iter()
        .filter(|event| matches!(event, PlatformEvent::HotKey(_) | PlatformEvent::HotKeyReleased(_)))
        .collect()
}

const SNAPPY_KEY: [Modifier; 3] = [Modifier::Ctrl, Modifier::Alt, Modifier::Meta];

/// A shortcut that reports being let go is let go as its key comes up, which the extension
/// sees in a keyboard grab while it's held, so the Snappy key held through several
/// presses of it reports each; and as its modifiers come up, when they come up first.
#[test]
fn a_shortcut_that_reports_its_release_is_let_go_as_its_key_or_its_modifiers_come_up() {
    let mut shell = shell!();
    let chord = KeyChord::snappy("KeyB", []);
    let send_to_back = HotKeyRequest {
        reports_release: true,
        ..HotKeyRequest::new(9, chord.combo(SnappyKey::DEFAULT))
    };
    assert!(shell.platform.register(&[send_to_back]).is_empty());
    shell.drain();
    let shortcut =
        |event: &PlatformEvent| matches!(event, PlatformEvent::HotKey(_) | PlatformEvent::HotKeyReleased(_));
    let released = |event: &PlatformEvent| *event == PlatformEvent::HotKeyReleased(9);

    shell.press_chord(&chord);
    shell.wait_for("the release", released);
    assert!(shortcut_events(&shell).is_empty(), "one press, one release");

    let key_b = key_codes::evdev_keycode("KeyB").unwrap();
    for modifier in SNAPPY_KEY {
        shell.modifier(modifier, true);
    }
    let mut presses = Vec::new();
    for _ in 0..3 {
        shell.key(key_b, true);
        std::thread::sleep(std::time::Duration::from_millis(60));
        shell.key(key_b, false);
        presses.extend(
            shell
                .wait_for("a press's release", released)
                .into_iter()
                .filter(shortcut),
        );
    }
    assert_eq!(
        presses,
        (0..3)
            .flat_map(|_| [PlatformEvent::HotKey(9), PlatformEvent::HotKeyReleased(9)])
            .collect::<Vec<_>>(),
        "the Snappy key held throughout, each press is let go as B comes up"
    );

    shell.key(key_b, true);
    for modifier in SNAPPY_KEY.into_iter().rev() {
        shell.modifier(modifier, false);
    }
    shell.wait_for("the release as the Snappy key comes up", released);
    shell.key(key_b, false);
    assert!(
        shortcut_events(&shell).is_empty(),
        "B coming up after reports nothing more"
    );

    shell.press_chord(&chord);
    shell.wait_for("the next press's release", released);
    shell.platform.unregister_all();
}

/// While a shortcut that reports being let go is held, the extension's keyboard grab holds
/// the pointer too, so a click reaches no window; it arrives as a press of its own, which
/// leaves a hold's window at the back as a click does everywhere else.
#[test]
fn a_click_while_a_shortcut_is_held_arrives_as_a_pointer_press() {
    let mut shell = shell!();
    let chord = KeyChord::snappy("KeyB", []);
    let send_to_back = HotKeyRequest {
        reports_release: true,
        ..HotKeyRequest::new(9, chord.combo(SnappyKey::DEFAULT))
    };
    assert!(shell.platform.register(&[send_to_back]).is_empty());
    shell.pointer(Point::new(700.0, 500.0));
    shell.drain();

    let key_b = key_codes::evdev_keycode("KeyB").unwrap();
    for modifier in SNAPPY_KEY {
        shell.modifier(modifier, true);
    }
    shell.key(key_b, true);
    shell.wait_for("the press", |event| *event == PlatformEvent::HotKey(9));
    shell.button(true);
    shell.button(false);
    let clicked = shell.wait_for("the click", |event| {
        matches!(event, PlatformEvent::PointerUp { .. })
    });
    assert!(
        clicked.iter().any(|event| matches!(
            event,
            PlatformEvent::PointerDown { at, window: None, .. } if *at == Point::new(700.0, 500.0)
        )),
        "{clicked:?}"
    );
    shell.key(key_b, false);
    shell.wait_for("the release", |event| *event == PlatformEvent::HotKeyReleased(9));
    for modifier in SNAPPY_KEY.into_iter().rev() {
        shell.modifier(modifier, false);
    }
    shell.platform.unregister_all();
}

/// Every default chord, moving between zones, to the nearest empty zone, focus, sending to
/// the back, the selection, the workspace steps, and switching to workspaces 1 to 9, is free
/// in GNOME.
#[test]
fn the_default_shortcuts_are_free() {
    let mut shell = shell!();
    let settings = Settings::defaults(Os::Linux);
    let mut chords: Vec<KeyChord> = settings
        .navigation
        .chords()
        .map(|(_, chord)| chord.clone())
        .collect();
    chords.extend(settings.workspaces.steps().map(|(_, chord)| chord.clone()));
    chords.extend((1..=9).filter_map(|n| Workspace::numbered(format!("workspace-{n}"), n).switch_shortcut));
    assert_eq!(chords.len(), 5 + 7 + 4 + 9);
    for code in ["Backslash", "KeyB"] {
        let default = KeyChord::snappy(code, []).combo(snappy_core::keys::SnappyKey::DEFAULT);
        assert!(
            chords
                .iter()
                .any(|chord| chord.combo(snappy_core::keys::SnappyKey::DEFAULT) == default),
            "{code}"
        );
    }
    let taken: Vec<String> = chords
        .iter()
        .filter(|chord| {
            !shell
                .platform
                .is_available(&chord.combo(snappy_core::keys::SnappyKey::DEFAULT))
        })
        .map(|chord| chord.long_label(Os::Linux))
        .collect();
    assert!(taken.is_empty(), "GNOME holds {taken:?}");
}

#[test]
fn chords_gnome_binds_are_reported_taken_and_snappys_own_are_free() {
    let mut shell = shell!();
    let super_a = KeyChord::new("KeyA", [Modifier::Meta]).combo(snappy_core::keys::SnappyKey::DEFAULT);
    let ctrl_super_one = KeyChord::new("Digit1", [Modifier::Ctrl, Modifier::Meta])
        .combo(snappy_core::keys::SnappyKey::DEFAULT);
    assert!(
        !shell.platform.is_available(&super_a),
        "Super+A shows the app grid"
    );
    assert!(
        !shell.platform.is_available(&ctrl_super_one),
        "Super+Ctrl+1 opens a new window"
    );
    let own = KeyChord::snappy("Digit1", []).combo(snappy_core::keys::SnappyKey::DEFAULT);
    assert!(
        shell
            .platform
            .register(&[HotKeyRequest::new(4, own.clone())])
            .is_empty()
    );
    assert!(shell.platform.is_available(&own));
    assert_eq!(
        shell.platform.register(&[HotKeyRequest::new(5, super_a)]),
        vec![5],
        "a chord GNOME binds is refused"
    );
}

#[test]
fn a_shortcut_press_arrives_as_its_hotkey_once() {
    let mut shell = shell!();
    let chord = KeyChord::snappy("Digit2", []);
    assert!(
        shell
            .platform
            .register(&[HotKeyRequest::new(
                7,
                chord.combo(snappy_core::keys::SnappyKey::DEFAULT)
            )])
            .is_empty()
    );
    shell.drain();
    shell.press_chord(&chord);
    shell.wait_for("the shortcut", |event| *event == PlatformEvent::HotKey(7));
    let more: Vec<PlatformEvent> = shell
        .drain()
        .into_iter()
        .filter(|event| matches!(event, PlatformEvent::HotKey(_)))
        .collect();
    assert!(more.is_empty(), "one press is one shortcut: {more:?}");

    shell.platform.unregister_all();
    shell.press_chord(&chord);
    assert!(
        !shell.drain().contains(&PlatformEvent::HotKey(7)),
        "released shortcuts do nothing"
    );
}
