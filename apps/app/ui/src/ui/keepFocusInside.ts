import type { KeyboardEvent } from "react";

/** Tab and Shift-Tab wrap around a dialog's controls, as a modal dialog keeps focus. */
export function keepFocusInside(event: KeyboardEvent<HTMLElement>) {
  const controls = [
    ...event.currentTarget.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled)"),
  ];
  const first = controls[0];
  const last = controls.at(-1);
  const at = document.activeElement;
  if (event.shiftKey ? at === first || !controls.includes(at as HTMLElement) : at === last) {
    event.preventDefault();
    (event.shiftKey ? last : first)?.focus();
  }
}
