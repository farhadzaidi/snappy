// Global shortcuts through GNOME Shell's accelerator grabs. The app sends each chord as
// physical keycodes and modifiers, so shortcuts follow the key on every keyboard layout. A
// grab is refused when GNOME Shell, Mutter, or another program already binds the chord, which
// doubles as the availability probe.
//
// Accelerators fire on presses alone. For a shortcut that reports being let go, the
// extension follows each press, numbered, until its key comes up or the app asks it to stop:
// it takes a keyboard grab of GNOME Shell's own, as the window switcher does to see Alt let
// go, and reports the key coming up, and it samples the modifiers each frame and reports
// them as they change. The app decides when the shortcut is let go. Meanwhile keys go to the
// grab, not to apps, and the grab holds the pointer too, so a button pressed and let go is
// reported as the click the windows don't get. When the grab is refused, the sampling alone
// follows the press.

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {BUTTON_MASK, SAMPLE_INTERVAL_MS} from './input.js';

/** Shortcuts work in the normal session only, not in the overview or on the lock screen. */
const ACTION_MODES = Shell.ActionMode.NORMAL;

/**
 * Grabs `accelerator`, without key repeats, in the normal session. Returns the grab's action,
 * or `Meta.KeyBindingAction.NONE` when something already binds the chord.
 */
export function grab(accelerator) {
    const action = global.display.grab_accelerator(accelerator, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT);
    if (action !== Meta.KeyBindingAction.NONE)
        Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), ACTION_MODES);
    return action;
}

export function ungrab(action) {
    Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NONE);
    global.display.ungrab_accelerator(action);
}

/** Where the pointer is, with the modifiers held, for an event in the grab. */
function pointerEvent(type, event) {
    const [x, y] = event.get_coords();
    return {type, x, y, mods: event.get_state() & ~BUTTON_MASK};
}

export class Shortcuts {
    constructor(emit) {
        this._emit = emit;
        /** Grab action to the app's shortcut: `{id, release}`. */
        this._actions = new Map();
        /** The press followed: `{press, keycode, mods}`, `mods` as last reported. */
        this._following = null;
        /** Counts the presses followed, so the app's answers name the one they're for. */
        this._presses = 0;
        this._sampler = 0;
        /** The keyboard grab while a press is followed, and the actor it gives input to. */
        this._grab = null;
        this._grabActor = null;
        global.display.connectObject('accelerator-activated', (_display, action) => {
            const shortcut = this._actions.get(action);
            if (shortcut !== undefined)
                this._pressed(shortcut);
        }, this);
    }

    /**
     * Replaces every grab with `keys`, `[{id, accelerator, release}]`, where `release`,
     * `{keycode}`, asks to follow the shortcut's presses. A press followed is no longer.
     * Returns the IDs refused.
     */
    register(keys) {
        this.unregisterAll();
        const refused = [];
        for (const {id, accelerator, release} of keys) {
            const action = grab(accelerator);
            if (action === Meta.KeyBindingAction.NONE)
                refused.push(id);
            else
                this._actions.set(action, {id, release});
        }
        return refused;
    }

    unregisterAll() {
        this._stopFollowing();
        for (const action of this._actions.keys())
            ungrab(action);
        this._actions.clear();
    }

    /** Reports a press, following it when asked to; it replaces any press followed. */
    _pressed({id, release}) {
        this._stopFollowing();
        if (release === undefined) {
            this._emit({type: 'hotkey', id});
            return;
        }
        this._presses += 1;
        this._following = {press: this._presses, keycode: release.keycode, mods: null};
        this._emit({type: 'hotkey', id, press: this._presses});
        this._grabKeyboard();
        this._sampler = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SAMPLE_INTERVAL_MS, () => {
            try {
                this._sample();
            } catch (error) {
                logError(error, 'Snappy: following a held shortcut');
            }
            return this._sampler === 0 ? GLib.SOURCE_REMOVE : GLib.SOURCE_CONTINUE;
        });
        this._sample();
    }

    /** Reports the modifiers held when they changed since the last report. */
    _sample() {
        if (this._following === null)
            return;
        const [, , state] = global.get_pointer();
        const mods = state & ~BUTTON_MASK;
        if (mods === this._following.mods)
            return;
        this._following.mods = mods;
        this._emit({type: 'heldModifiers', press: this._following.press, mods});
    }

    /**
     * Takes the keyboard, so the followed key's coming up reaches the extension. Its repeats,
     * and any other key, go nowhere meanwhile. GNOME Shell refuses the grab while something
     * of its own holds the keyboard; the sampling then follows the press alone.
     */
    _grabKeyboard() {
        if (this._grabActor === null) {
            this._grabActor = new Clutter.Actor({reactive: true});
            this._grabActor.connect('key-release-event', (_actor, event) => {
                if (this._following !== null && event.get_key_code() === this._following.keycode) {
                    const {press} = this._following;
                    this._stopFollowing();
                    this._emit({type: 'heldKeyUp', press});
                }
                return Clutter.EVENT_STOP;
            });
            this._grabActor.connect('key-press-event', () => Clutter.EVENT_STOP);
            this._grabActor.connect('button-press-event', (_actor, event) => {
                this._emit(pointerEvent('pointerDown', event));
                return Clutter.EVENT_STOP;
            });
            this._grabActor.connect('button-release-event', (_actor, event) => {
                this._emit(pointerEvent('pointerUp', event));
                return Clutter.EVENT_STOP;
            });
            Main.uiGroup.add_child(this._grabActor);
        }
        const taken = Main.pushModal(this._grabActor, {actionMode: ACTION_MODES});
        if ((taken.get_seat_state() & Clutter.GrabState.KEYBOARD) === 0) {
            Main.popModal(taken);
            return;
        }
        this._grab = taken;
    }

    /** Stops following press `press`, as the app asks, if it's still the one followed. */
    stopFollowing(press) {
        if (this._following?.press === press)
            this._stopFollowing();
    }

    /** Stops following the press followed, if any: stops sampling, and gives the keyboard back. */
    _stopFollowing() {
        this._following = null;
        if (this._sampler !== 0)
            GLib.source_remove(this._sampler);
        this._sampler = 0;
        if (this._grab !== null)
            Main.popModal(this._grab);
        this._grab = null;
    }

    /** Whether nothing binds `accelerator`: grabbed and released straight away. */
    isFree(accelerator) {
        const action = grab(accelerator);
        if (action === Meta.KeyBindingAction.NONE)
            return false;
        ungrab(action);
        return true;
    }

    destroy() {
        this.unregisterAll();
        global.display.disconnectObject(this);
        this._grabActor?.destroy();
        this._grabActor = null;
    }
}
