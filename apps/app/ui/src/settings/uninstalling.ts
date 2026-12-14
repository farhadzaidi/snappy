// Removing Snappy from the Settings page: asking first, then what the uninstall says as it
// goes, and how it ended.

import type { Uninstaller } from "../bridge/bridge";
import { Observable } from "../state/observable";

export type UninstallStep =
  | { step: "asking" }
  | { step: "running"; lines: string[] }
  /** Everything is gone. OK closes the app; on Windows the shell has already closed it. */
  | { step: "uninstalled"; lines: string[] }
  /**
   * Something is left, or the uninstall couldn't start, which `message` then says. Closing
   * goes back to the app while the daemon is still there, and closes the app otherwise.
   */
  | { step: "failed"; lines: string[]; message: string | null; daemonConnected: boolean };

/** What the uninstall dialog shows, or null while it's closed. */
export class Uninstalling {
  readonly step = new Observable<UninstallStep | null>(null);

  constructor(private readonly uninstaller: Uninstaller) {}

  ask(): void {
    if (this.step.get() === null) {
      this.step.set({ step: "asking" });
    }
  }

  /** Close the dialog before anything started. */
  cancel(): void {
    if (this.step.get()?.step === "asking") {
      this.step.set(null);
    }
  }

  async start(deleteSettings: boolean): Promise<void> {
    if (this.step.get()?.step !== "asking") {
      return;
    }
    const lines: string[] = [];
    this.step.set({ step: "running", lines });
    const said = (line: string) => {
      lines.push(line);
      this.step.set({ step: "running", lines: [...lines] });
    };
    try {
      const outcome = await this.uninstaller.run(deleteSettings, said);
      this.step.set(
        outcome.succeeded
          ? { step: "uninstalled", lines: [...lines] }
          : { step: "failed", lines: [...lines], message: null, daemonConnected: outcome.daemonConnected },
      );
    } catch (refusal) {
      this.step.set({ step: "failed", lines: [...lines], message: String(refusal), daemonConnected: true });
    }
  }

  /** OK after a complete uninstall: close the app. */
  finish(): void {
    if (this.step.get()?.step === "uninstalled") {
      this.uninstaller.quit();
    }
  }

  /** Close the dialog after a failure: back to the app, or out of it once the daemon has gone. */
  close(): void {
    const step = this.step.get();
    if (step?.step !== "failed") {
      return;
    }
    if (step.daemonConnected) {
      this.step.set(null);
    } else {
      this.uninstaller.quit();
    }
  }
}
