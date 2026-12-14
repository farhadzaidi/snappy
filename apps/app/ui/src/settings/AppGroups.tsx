// The groups about Snappy itself: starting at login, the snappy command in Terminal, backups,
// and the debug log.

import { useAppState, useSend, useServices } from "../state/services";
import { Button } from "../ui/Button";
import { Group, Row } from "../ui/Group";
import { Toggle } from "../ui/Toggle";
import { exportSettings, importSettings } from "./settingsBackup";

/** The login item. */
export function StartupGroup() {
  const { loginItemEnabled } = useAppState();
  const send = useSend();
  return (
    <Group
      title="Startup"
      caption="Open Snappy at login."
      info="Snappy starts in the background when you log in."
    >
      <Toggle
        label="Open at login"
        checked={loginItemEnabled}
        onChange={(enabled) => void send({ kind: "setLoginItem", enabled })}
      />
    </Group>
  );
}

/**
 * The `snappy` command in Terminal, for a macOS copy no installer linked, as one dragged from
 * the disk image. Elsewhere the installers put it on the PATH, and the group doesn't show.
 */
export function TerminalGroup() {
  const { terminalCommand } = useAppState();
  const send = useSend();
  if (terminalCommand === "unavailable") {
    return null;
  }
  return (
    <Group
      title="Terminal"
      caption="Run Snappy from the command line."
      info="Adding the command links it in /usr/local/bin, which asks for an administrator's password."
    >
      {terminalCommand === "ready" ? (
        <Row label="snappy is ready in Terminal">{null}</Row>
      ) : (
        <Row label="Use snappy in Terminal">
          <Button
            disabled={terminalCommand === "adding"}
            onClick={() => void send({ kind: "addTerminalCommand" })}
          >
            {terminalCommand === "adding" ? "Adding…" : "Add"}
          </Button>
        </Row>
      )}
    </Group>
  );
}

/** Import and export through the system file pickers. */
export function BackupGroup() {
  const { bridge, client } = useServices();

  return (
    <Group
      title="Backup & restore"
      caption="Save layouts and preferences to a file, or load them from one."
      info="Importing replaces your settings and turns workspaces off."
    >
      <div className="button-row">
        <Button onClick={() => void importSettings(bridge.files, client)}>Import settings</Button>
        <Button onClick={() => void exportSettings(bridge.files, client)}>Export settings</Button>
      </div>
    </Group>
  );
}

/** The debug log, for finding out why something didn't behave as expected. */
export function DebugGroup() {
  const { settings, debugLogPath } = useAppState();
  const send = useSend();
  return (
    <Group
      title="Debug"
      caption="A record of what Snappy does, to share when you report a problem. It never includes window titles."
      info="Turn it on, reproduce the problem, then share the file below."
    >
      <Toggle
        label="Debug log"
        checked={settings.debugLog}
        onChange={(enabled) => void send({ kind: "setDebugLog", enabled })}
      />
      {settings.debugLog && <p className="muted debug-log-path">{debugLogPath}</p>}
    </Group>
  );
}
