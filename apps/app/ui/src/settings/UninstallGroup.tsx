// Removing Snappy from the end of the Settings page, through the same `snappy uninstall` a
// terminal runs.

import { useEffect, useId, useRef, useState } from "react";

import { useObservable } from "../state/observable";
import { useServices } from "../state/services";
import { Button } from "../ui/Button";
import { Group } from "../ui/Group";
import { TrashIcon } from "../ui/icons";
import { keepFocusInside } from "../ui/keepFocusInside";
import { Uninstalling, type UninstallStep } from "./uninstalling";

const TITLES: Record<UninstallStep["step"], string> = {
  asking: "Uninstall Snappy?",
  running: "Uninstalling Snappy…",
  uninstalled: "Snappy is uninstalled",
  failed: "Snappy isn't fully uninstalled",
};

/** The button that removes Snappy, and the dialog that asks first and then follows along. */
export function UninstallGroup() {
  const { bridge } = useServices();
  const [uninstalling] = useState(() => new Uninstalling(bridge.uninstaller));
  const step = useObservable(uninstalling.step);

  return (
    <Group
      title="Uninstall"
      caption="Remove Snappy and everything it added from this computer."
      info="Your settings stay, for installing Snappy again, unless you choose to delete them."
    >
      <div className="button-row">
        <Button variant="destructive" onClick={() => uninstalling.ask()}>
          Uninstall Snappy…
        </Button>
      </div>
      {step !== null && <UninstallDialog step={step} uninstalling={uninstalling} />}
    </Group>
  );
}

function UninstallDialog({ step, uninstalling }: { step: UninstallStep; uninstalling: Uninstalling }) {
  const [deleteSettings, setDeleteSettings] = useState(false);
  const cancel = useRef<HTMLButtonElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const messageId = useId();
  const log = useRef<HTMLOListElement>(null);
  const lines = step.step === "asking" ? [] : step.lines;

  useEffect(() => cancel.current?.focus(), []);
  useEffect(() => {
    if (step.step === "failed") {
      close.current?.focus();
    }
  }, [step.step]);
  useEffect(() => {
    log.current?.lastElementChild?.scrollIntoView({ block: "nearest" });
  }, [lines.length]);

  return (
    <div className="dialog-backdrop">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={messageId}
        aria-busy={step.step === "running"}
        className="dialog uninstall-dialog"
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.stopPropagation();
            if (step.step === "asking") {
              uninstalling.cancel();
            } else {
              uninstalling.close();
            }
          } else if (event.key === "Tab") {
            keepFocusInside(event);
          }
        }}
      >
        <div className="dialog-icon">
          <TrashIcon />
        </div>
        <h2 id={titleId} className="dialog-title">
          {TITLES[step.step]}
        </h2>
        <p id={messageId} className="dialog-message">
          {message(step)}
        </p>
        {step.step === "asking" && (
          <label className="checkbox">
            <input
              type="checkbox"
              checked={deleteSettings}
              onChange={(event) => setDeleteSettings(event.target.checked)}
            />
            Also delete my settings
          </label>
        )}
        {lines.length > 0 && (
          <ol ref={log} className="uninstall-log" aria-label="What the uninstall did" aria-live="polite">
            {lines.map((line, index) => (
              <li key={index}>{line}</li>
            ))}
          </ol>
        )}
        {step.step === "asking" && (
          <div className="dialog-actions">
            <Button ref={cancel} onClick={() => uninstalling.cancel()}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={() => void uninstalling.start(deleteSettings)}>
              Uninstall
            </Button>
          </div>
        )}
        {step.step === "failed" && (
          <div className="dialog-actions">
            <Button ref={close} onClick={() => uninstalling.close()}>
              Close
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

function message(step: UninstallStep): string {
  switch (step.step) {
    case "asking":
      return "Snappy quits, brings back any windows it hid, and removes itself from this computer.";
    case "running":
      return "This takes a moment. Your password may be asked for to remove the program.";
    case "uninstalled":
      return "Snappy closes in a moment.";
    case "failed":
      return step.message ?? "Some of Snappy is still here. What's left is listed below.";
  }
}
