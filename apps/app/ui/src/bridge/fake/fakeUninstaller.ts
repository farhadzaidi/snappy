// The shell's uninstall for `pnpm dev` and the tests: it says what `snappy uninstall` would
// and ends as told, without removing anything.

import type { UninstallOutcome, Uninstaller } from "../bridge";

/** What a complete uninstall of the .dmg's copy says, keeping the settings. */
export const FAKE_UNINSTALL_LINES = [
  "Snappy is in /Applications/Snappy.app.",
  "Quit Snappy.",
  "Turned off Open at login.",
  "Took Snappy off the Accessibility list.",
  "Deleted /Users/snappy/Library/Application Support/Snappy/state.",
  "Deleted /Applications/Snappy.app.",
  "Snappy is uninstalled.",
];

export class FakeUninstaller implements Uninstaller {
  /** Whether each run was asked to delete the settings, in order. */
  readonly runs: boolean[] = [];
  quitCount = 0;
  lines: string[] = FAKE_UNINSTALL_LINES;
  outcome: UninstallOutcome = { succeeded: true, daemonConnected: false };
  /** The message to refuse to start with, as when the shell can't find the uninstall. */
  refusal: string | null = null;
  private held: (() => void)[] | null = null;

  async run(deleteSettings: boolean, onLine: (line: string) => void): Promise<UninstallOutcome> {
    this.runs.push(deleteSettings);
    if (this.refusal !== null) {
      throw this.refusal;
    }
    const [first, ...rest] = this.lines;
    if (first !== undefined) {
      onLine(first);
    }
    if (this.held !== null) {
      await new Promise<void>((resolve) => this.held?.push(resolve));
    }
    rest.forEach(onLine);
    return this.outcome;
  }

  quit(): void {
    this.quitCount += 1;
  }

  /** Keep each run after its first line until `release`, as a slow uninstall would. */
  hold(): void {
    this.held ??= [];
  }

  /** Let held runs finish, and finish at once again. */
  release(): void {
    const held = this.held ?? [];
    this.held = null;
    held.forEach((resolve) => resolve());
  }
}
