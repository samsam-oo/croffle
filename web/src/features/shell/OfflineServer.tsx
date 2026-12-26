import { useEffect, useState } from "react";

import { useServerSetup } from "../../server";
import { Button } from "../../ui";
import { Problem } from "../settings/Problem";
import { Notice } from "./Notice";

/** A shorter loss of the connection shows in the strip at the top only. */
const PATIENCE_MS = 10_000;

/**
 * Offers another server once this one has been out of reach for a while.
 * Rendered only while offline, in the apps that can change their server.
 */
export function OfflineServer() {
  const [waited, setWaited] = useState(false);
  const { open, problem } = useServerSetup();
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setWaited(true);
    }, PATIENCE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  if (!waited) {
    return null;
  }
  return (
    <Notice
      label="Server connection"
      lead="Cannot reach the server."
      actions={
        <>
          <Button variant="secondary" size="sm" onClick={open}>
            Change server…
          </Button>
          <Problem>{problem}</Problem>
        </>
      }
    >
      <span className="wrap-break-word">
        Still trying to connect to {window.location.origin}.
      </span>
    </Notice>
  );
}
