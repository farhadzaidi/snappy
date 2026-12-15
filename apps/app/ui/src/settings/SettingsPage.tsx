import { About } from "./About";
import { BackupGroup, DebugGroup, StartupGroup, TerminalGroup } from "./AppGroups";
import { ResetGroup } from "./Resets";
import { ShortcutGroups } from "./ShortcutGroups";
import { SnappingGroup } from "./SnappingGroup";
import { SnappyKeyGroup } from "./SnappyKeyGroup";
import { UninstallGroup } from "./UninstallGroup";

/** The Settings page. */
export function SettingsPage() {
  return (
    <div className="settings-page">
      <div className="settings-column">
        <h1 className="page-title">Global settings</h1>
        <SnappingGroup />
        <SnappyKeyGroup />
        <ShortcutGroups />
        <StartupGroup />
        <TerminalGroup />
        <BackupGroup />
        <DebugGroup />
        <ResetGroup />
        <UninstallGroup />
        <About />
      </div>
    </div>
  );
}
