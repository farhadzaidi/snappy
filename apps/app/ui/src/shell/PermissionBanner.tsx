import { useId } from "react";

import { useAppState, useSend } from "../state/services";
import { Button } from "../ui/Button";
import { AlertIcon } from "../ui/icons";

/**
 * Where the platform asks for a permission and it's missing, what it's for and a button to the
 * settings that grant it. The daemon watches for the grant while the window is open, so the
 * banner goes by itself once it's given.
 */
export function PermissionBanner() {
  const { snapping } = useAppState();
  const send = useSend();
  const titleId = useId();
  if (!snapping.needsPermission || snapping.permissionGranted) {
    return null;
  }
  return (
    <section className="permission-banner" aria-labelledby={titleId}>
      <span className="permission-banner-icon">
        <AlertIcon size={22} />
      </span>
      <div className="permission-banner-text">
        <h2 id={titleId} className="permission-banner-title">
          Snappy needs Accessibility access
        </h2>
        <p>Snappy moves windows through Accessibility. Allow Snappy there, and this goes away by itself.</p>
      </div>
      <Button variant="primary" onClick={() => void send({ kind: "openPermissionSettings" })}>
        Open System Settings
      </Button>
    </section>
  );
}
