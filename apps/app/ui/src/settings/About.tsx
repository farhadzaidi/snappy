// The fine print at the foot of the Settings page: Snappy's version and author, its license,
// and links to the license, the source, the issue tracker, and the third-party notices.

import { Fragment, useEffect, useState } from "react";

import type { AboutLink } from "../bridge/bridge";
import { useServices } from "../state/services";

const AUTHOR = "Syed F Zaidi";
const LICENSE_NOTE = "Free software under the GNU GPL, version 3 or later";

const LINKS: readonly { link: AboutLink; label: string }[] = [
  { link: "license", label: "License" },
  { link: "source", label: "Source code" },
  { link: "issues", label: "Report a bug" },
  { link: "notices", label: "Third-party notices" },
];

/** Snappy's version, author, and license, then its links, as quiet text under the last group. */
export function About() {
  const { bridge } = useServices();
  const [version, setVersion] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    void bridge.appVersion().then((found) => {
      if (current) setVersion(found);
    });
    return () => {
      current = false;
    };
  }, [bridge]);

  // Without the version until the shell reports it.
  const name = version ? `Snappy ${version}` : "Snappy";
  return (
    <footer className="about">
      <p>
        {name} · by {AUTHOR} · {LICENSE_NOTE}
      </p>
      <p>
        {LINKS.map(({ link, label }, index) => (
          <Fragment key={link}>
            {index > 0 && <span aria-hidden="true"> · </span>}
            <button type="button" className="about-link" onClick={() => bridge.openLink(link)}>
              {label}
            </button>
          </Fragment>
        ))}
      </p>
    </footer>
  );
}
