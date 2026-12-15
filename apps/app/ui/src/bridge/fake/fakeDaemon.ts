// An in-memory daemon for `pnpm dev` and the tests. It speaks the same messages as the real
// one, applies commands with the real `snappy-core` rules, and records every command.

import type { KeyChord, Modifier, PlatformName } from "../../core/model";
import { core } from "../../core/snappyCore";
import type { Bridge, Transport } from "../bridge";
import type { AppState, Command, ToApp } from "../protocol";
import type { FakeFiles } from "./fakeFiles";
import type { FakeUninstaller } from "./fakeUninstaller";
import type { FakeWindow } from "./fakeWindow";
import { FAKE_DISPLAYS, initialState } from "./fixtures";
import { applyCommand, terminalCommandAdded, withDerivedState } from "./reducer";

/** The daemon's protocol version; `snappy-ipc` checks this copy matches its own. */
const PROTOCOL_VERSION = 10;

/**
 * The same key for every spelling of one shortcut, such as Snappy + K and its modifiers held
 * by hand: the modifiers to hold with the Snappy key standing for `snappyKey`.
 */
function comboKey(chord: KeyChord, snappyKey: Modifier[]): string {
  const expanded = core.expandChord(chord, snappyKey);
  return `${[...expanded.mods].sort().join("+")}+${expanded.code}`;
}

export class FakeDaemon implements Transport {
  readonly commands: Command[] = [];
  private state: AppState;
  private readonly listeners = new Set<(message: ToApp) => void>();
  private readonly takenByOtherApps = new Set<string>();
  private capsLockRefusal: string | undefined;
  private terminalCommandRefusal: string | undefined;
  /** How adding the terminal command ends: added, not added, or held until `finishAddingTerminalCommand`. */
  private terminalCommandEnding: "added" | "notAdded" | "held" = "added";
  /** Probe answers kept back, while `holdProbeAnswers` holds them. */
  private heldProbeAnswers: ToApp[] | null = null;

  constructor(platform: PlatformName) {
    this.state = initialState(platform);
  }

  listen(onMessage: (message: ToApp) => void): () => void {
    this.listeners.add(onMessage);
    this.deliver(onMessage, [{ type: "hello", protocolVersion: PROTOCOL_VERSION }, this.stateMessage()]);
    return () => this.listeners.delete(onMessage);
  }

  send(id: number, command: Command): void {
    this.commands.push(command);
    const snappyKey = this.state.settings.snappyKey;
    const outcome = applyCommand(this.state, command, {
      isAvailable: (chord) => !this.takenByOtherApps.has(comboKey(chord, snappyKey)),
      capsLockRefusal: this.capsLockRefusal,
      terminalCommandRefusal: this.terminalCommandRefusal,
    });
    this.state = outcome.state;

    const error =
      outcome.error === null ? null : { message: outcome.error, shortcut: outcome.shortcut ?? null };
    const messages: ToApp[] = [{ type: "reply", id, error }];
    if (outcome.exported !== undefined) {
      // Before the reply, as the daemon sends it.
      messages.unshift({ type: "exportedSettings", contents: outcome.exported });
    }
    if (outcome.probe !== undefined) {
      const answer: ToApp = { type: "probeResult", available: outcome.probe };
      (this.heldProbeAnswers ?? messages).push(answer);
    }
    messages.push(this.stateMessage());
    this.listeners.forEach((listener) => this.deliver(listener, messages));
    if (command.kind === "addTerminalCommand" && this.terminalCommandEnding !== "held") {
      this.finishAddingTerminalCommand(this.terminalCommandEnding === "added");
    }
  }

  /**
   * Refuse to add the terminal command with `reason`, as for a file in its place that isn't
   * Snappy's, or stop refusing with `undefined`.
   */
  refuseTerminalCommand(reason: string | undefined): void {
    this.terminalCommandRefusal = reason;
  }

  /**
   * End each later adding of the terminal command as added, as not added, as when the password
   * dialog is cancelled, or hold it until `finishAddingTerminalCommand`.
   */
  endTerminalCommand(ending: "added" | "notAdded" | "held"): void {
    this.terminalCommandEnding = ending;
  }

  /** End the adding of the terminal command under way, as the daemon reports it. */
  finishAddingTerminalCommand(added: boolean): void {
    if (this.state.terminalCommand === "adding") {
      this.patchState((state) => terminalCommandAdded(state, added));
    }
  }

  /**
   * Make the availability probe refuse `chord`, as if another app had registered it. A
   * Snappy key chord is taken with the modifiers the Snappy key stands for now.
   */
  takeShortcut(chord: KeyChord): void {
    this.takenByOtherApps.add(comboKey(chord, this.state.settings.snappyKey));
  }

  /**
   * Refuse Caps Lock as the Snappy key with `reason`, as when the system already remaps it,
   * or stop refusing with `undefined`.
   */
  refuseCapsLock(reason: string | undefined): void {
    this.capsLockRefusal = reason;
  }

  /** Keep availability answers back until `answerProbes`, as a daemon slow to ask the OS would. */
  holdProbeAnswers(): void {
    this.heldProbeAnswers ??= [];
  }

  /** Send the availability answers kept back, and answer at once again. */
  answerProbes(): void {
    const answers = this.heldProbeAnswers ?? [];
    this.heldProbeAnswers = null;
    this.listeners.forEach((listener) => this.deliver(listener, answers));
  }

  /** Replace part of the state and broadcast it, as the daemon does after a change. */
  patchState(change: (state: AppState) => AppState): void {
    this.state = change(this.state);
    this.listeners.forEach((listener) => this.deliver(listener, [this.stateMessage()]));
  }

  /**
   * Grant the permission or take it away, as someone does in the system's settings while the
   * daemon watches; snapping and workspaces follow as the daemon's do.
   */
  setPermissionGranted(granted: boolean): void {
    this.patchState((state) =>
      withDerivedState({ ...state, snapping: { ...state.snapping, permissionGranted: granted } }),
    );
  }

  private stateMessage(): ToApp {
    return { type: "state", ...this.state };
  }

  /** Messages arrive asynchronously, as they do over the pipe. */
  private deliver(listener: (message: ToApp) => void, messages: ToApp[]): void {
    setTimeout(() => messages.forEach(listener), 0);
  }
}

/** The version the fake app reports. */
const FAKE_APP_VERSION = "1.1.0";

export function fakeBridge(
  daemon: FakeDaemon,
  files: FakeFiles,
  shellWindow: FakeWindow,
  uninstaller: FakeUninstaller,
): Bridge {
  return {
    transport: daemon,
    files,
    uninstaller,
    windowDisplayFrame: () => Promise.resolve(FAKE_DISPLAYS[0]?.frame ?? null),
    showWindow: () => shellWindow.show(),
    appVersion: () => Promise.resolve(FAKE_APP_VERSION),
    // A browser tab has nothing to open the links with.
    openLink: () => undefined,
  };
}
