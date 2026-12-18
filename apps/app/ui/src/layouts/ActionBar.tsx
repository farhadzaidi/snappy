import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { ToolButton } from "../ui/Button";
import { useElementSize } from "../ui/useElementSize";

/** One action in an action bar. Actions sharing a `group` sit together, with a divider
 * between groups. */
export interface BarAction {
  id: string;
  label: string;
  icon: ReactNode;
  group: number;
  onSelect: (event: MouseEvent<HTMLButtonElement>) => void;
  /** Called when the pointer goes down on the action, before it is selected. */
  onPress?: () => void;
  pressed?: boolean;
  disabled?: boolean;
  destructive?: boolean;
}

interface ActionBarProps {
  label: string;
  /** A control before the actions that always keeps its label. */
  lead?: ReactNode;
  actions: BarAction[];
  /** Panels that belong to the bar, such as a confirmation, given the bar to anchor to. */
  children?: (bar: RefObject<HTMLDivElement | null>) => ReactNode;
}

/**
 * A toolbar as wide as its column that keeps every action on one row, in the same order.
 * Actions keep their labels from the first on, as many as fit; the rest show icons alone,
 * so one more action costs the last label, not all of them. The bar is laid out unseen
 * with every label and with none, and decides from those measured widths rather than a
 * guess.
 */
export function ActionBar({ label, lead, actions, children }: ActionBarProps) {
  const frame = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const labelledCopy = useRef<HTMLDivElement>(null);
  const compactCopy = useRef<HTMLDivElement>(null);
  const available = useElementSize(frame).width;
  // Fonts loading change the measured widths, and so these sizes.
  const labelledWidth = useElementSize(labelledCopy).width;
  const compactWidth = useElementSize(compactCopy).width;
  const [labelled, setLabelled] = useState(actions.length);

  useLayoutEffect(() => {
    const widths = (copy: RefObject<HTMLDivElement | null>) =>
      Array.from(
        copy.current?.querySelectorAll<HTMLElement>("[data-bar-action]") ?? [],
        (button) => button.getBoundingClientRect().width,
      );
    const full = widths(labelledCopy);
    const bare = widths(compactCopy);
    let width = compactWidth;
    let fitting = 0;
    while (fitting < full.length && width + (full[fitting] ?? 0) - (bare[fitting] ?? 0) <= available) {
      width += (full[fitting] ?? 0) - (bare[fitting] ?? 0);
      fitting += 1;
    }
    setLabelled(fitting);
  }, [available, labelledWidth, compactWidth, actions.length]);

  return (
    <div className="action-bar-frame" ref={frame}>
      <div className="action-bar-anchor" ref={bar}>
        <BarRow label={label} lead={lead} actions={actions} labelled={labelled} />
        {children?.(bar)}
      </div>
      <div className="action-bar-measure" ref={labelledCopy} aria-hidden="true">
        <BarRow lead={lead} actions={actions} labelled={actions.length} />
      </div>
      <div className="action-bar-measure" ref={compactCopy} aria-hidden="true">
        <BarRow lead={lead} actions={actions} labelled={0} />
      </div>
    </div>
  );
}

/**
 * The bar's row, its buttons sharing its width evenly: a faint line between neighbors, and
 * a plain one between groups. The first `labelled` actions show their labels. Without a
 * label it is a copy for measuring, which nobody sees or reaches.
 */
function BarRow({
  label,
  lead,
  actions,
  labelled,
}: {
  label?: string;
  lead?: ReactNode;
  actions: BarAction[];
  labelled: number;
}) {
  return (
    <div className="action-bar" role={label ? "toolbar" : undefined} aria-label={label}>
      {lead}
      {actions.map((action, index) => {
        const previous = actions[index - 1];
        const newGroup = previous !== undefined && previous.group !== action.group;
        return (
          <Fragment key={action.id}>
            {(lead !== undefined || previous !== undefined) && (
              <span className={newGroup ? "action-divider" : "action-separator"} aria-hidden="true" />
            )}
            <ToolButton
              icon={action.icon}
              label={action.label}
              compact={index >= labelled}
              data-bar-action
              aria-pressed={action.pressed}
              disabled={action.disabled}
              className={action.destructive ? "tool-button-destructive" : ""}
              onPointerDown={action.onPress}
              onClick={action.onSelect}
            />
          </Fragment>
        );
      })}
    </div>
  );
}
