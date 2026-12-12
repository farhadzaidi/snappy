import { useAppState, useSend } from "../state/services";
import { PauseIcon, PlayIcon } from "../ui/icons";

/** Said on the button while it can't turn snapping on, without a reason of the platform's. */
const NEEDS_PERMISSION = "Allow Snappy in Accessibility first.";

/**
 * "Snapping on" while live, and "Enable snapping" otherwise. A click turns snapping off while
 * live and on otherwise. It waits while snapping can't run, or the permission it needs is
 * missing, which the banner above the page asks for.
 */
export function SnappingButton() {
  const { snapping } = useAppState();
  const send = useSend();
  const missingPermission = snapping.needsPermission && !snapping.permissionGranted;
  const reason = snapping.unavailableReason ?? (missingPermission ? NEEDS_PERMISSION : null);

  return (
    <button
      type="button"
      className="snapping-button"
      data-live={snapping.live}
      aria-pressed={snapping.live}
      disabled={reason !== null}
      title={reason ?? undefined}
      onClick={() => void send({ kind: "setSnapping", enabled: !snapping.live })}
    >
      <span className="status-dot" aria-hidden="true" />
      <span>{snapping.live ? "Snapping on" : "Enable snapping"}</span>
      {snapping.live ? <PauseIcon /> : <PlayIcon />}
    </button>
  );
}
