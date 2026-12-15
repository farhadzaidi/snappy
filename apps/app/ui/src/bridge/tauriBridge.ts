import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";

import type { Rect } from "../core/model";
import { EXPORT_FILE_NAME, type Bridge, type Transport, type UninstallOutcome } from "./bridge";
import type { ToApp } from "./protocol";

/** The events the Rust shell relays daemon messages and the uninstall's lines on; the shell checks the names match its own. */
const MESSAGE_EVENT = "snappy://message";
const UNINSTALL_EVENT = "snappy://uninstall";
/** The Rust shell's commands. */
const UI_READY = "ui_ready";
const SHOW_WINDOW = "show_window";
const SEND_COMMAND = "send_command";
const WINDOW_DISPLAY_FRAME = "window_display_frame";
const READ_SETTINGS_FILE = "read_settings_file";
const WRITE_SETTINGS_FILE = "write_settings_file";
const UNINSTALL = "uninstall";
const OPEN_LINK = "open_link";
const QUIT = "quit";
const SETTINGS_FILES = [{ name: "Snappy settings", extensions: ["json"] }];

const transport: Transport = {
  listen(onMessage) {
    let stopped = false;
    let stop: (() => void) | undefined;
    void listen<ToApp>(MESSAGE_EVENT, (event) => onMessage(event.payload)).then((unlisten) => {
      if (stopped) {
        unlisten();
        return;
      }
      stop = unlisten;
      // The shell holds daemon messages until the UI is listening.
      void invoke(UI_READY);
    });
    return () => {
      stopped = true;
      stop?.();
    };
  },

  send(id, command) {
    void invoke(SEND_COMMAND, { id, command });
  },
};

export const tauriBridge: Bridge = {
  transport,
  files: {
    chooseImportPath: () => open({ multiple: false, directory: false, filters: SETTINGS_FILES }),
    chooseExportPath: () => save({ defaultPath: EXPORT_FILE_NAME, filters: SETTINGS_FILES }),
    // The shell rejects with the error's message for the user.
    read: (path) => invoke<string>(READ_SETTINGS_FILE, { path }),
    write: async (path, contents) => {
      await invoke(WRITE_SETTINGS_FILE, { path, contents });
    },
  },
  uninstaller: {
    // The shell rejects with the error's message for the user.
    run: async (deleteSettings, onLine) => {
      const stop = await listen<string>(UNINSTALL_EVENT, (event) => onLine(event.payload));
      try {
        return await invoke<UninstallOutcome>(UNINSTALL, { deleteSettings });
      } finally {
        stop();
      }
    },
    quit: () => void invoke(QUIT),
  },
  windowDisplayFrame: () => invoke<Rect | null>(WINDOW_DISPLAY_FRAME),
  showWindow: () => void invoke(SHOW_WINDOW),
  appVersion: () => getVersion(),
  openLink: (link) => void invoke(OPEN_LINK, { link }),
};
