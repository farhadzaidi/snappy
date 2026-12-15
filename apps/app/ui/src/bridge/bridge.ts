import type { Rect } from "../core/model";
import type { Command, ToApp } from "./protocol";

/** The pipe to the daemon: daemon messages in, commands out. */
export interface Transport {
  /** Start receiving daemon messages. Returns a function that stops receiving. */
  listen(onMessage: (message: ToApp) => void): () => void;
  send(id: number, command: Command): void;
}

/**
 * The files settings are imported from and exported to. The app reads and writes them, not
 * the daemon: a file picker grants the chosen file to the app, which showed it.
 */
export interface SettingsFiles {
  /** The file picker for import. Null when cancelled. */
  chooseImportPath(): Promise<string | null>;
  /** The file picker for export. Null when cancelled. */
  chooseExportPath(): Promise<string | null>;
  /** The file's text. Rejects with a message for the user. */
  read(path: string): Promise<string>;
  /** Write `contents` to the file. Rejects with a message for the user. */
  write(path: string, contents: string): Promise<void>;
}

/** How an uninstall from the window ended. After one that succeeded on Windows, the shell closes the app. */
export interface UninstallOutcome {
  succeeded: boolean;
  /** Whether the daemon is still there, as when the uninstall stopped before quitting it. */
  daemonConnected: boolean;
}

/** Removing Snappy from its window, through the same `snappy uninstall` a terminal runs. */
export interface Uninstaller {
  /**
   * Uninstall, deleting the settings too when asked, and call `onLine` with each line the
   * uninstall says. Rejects with a message for the user when it can't start.
   */
  run(deleteSettings: boolean, onLine: (line: string) => void): Promise<UninstallOutcome>;
  /** Close the app: after a complete uninstall, or one that stopped part way and left no daemon. */
  quit(): void;
}

/**
 * The links at the foot of the Settings page. The shell knows where each one leads, so the
 * window can't ask it to open any other address.
 */
export type AboutLink = "license" | "source" | "issues" | "notices";

export interface Bridge {
  transport: Transport;
  files: SettingsFiles;
  uninstaller: Uninstaller;
  /** The frame of the display the window is on, so the display chooser starts there. */
  windowDisplayFrame(): Promise<Rect | null>;
  /** Show the window, which stays hidden until the UI has drawn, and bring it forward. */
  showWindow(): void;
  /** Snappy's version, as the app was built. */
  appVersion(): Promise<string>;
  /** Open `link`: a page in the browser, or an installed file in its viewer. */
  openLink(link: AboutLink): void;
}

/** The file name export suggests. */
export const EXPORT_FILE_NAME = "Snappy-layouts.json";

/**
 * The shell's messages for a file it can't read or write, also shown when a failure comes
 * without one. The shell checks they match its own.
 */
export const UNREADABLE_FILE = "Couldn't read that file.";
export const UNWRITABLE_FILE = "Couldn't save to that file.";
