import { useEffect, useState } from "react";

import { useServerSetup } from "../../server";
import { Button } from "../../ui";
import { Problem } from "../settings/Problem";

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
    <div
      data-slot="workspace-problem"
      role="group"
      aria-label="Server connection"
      className="
        shrink-0 edge-top edge-right edge-left bg-warning/10 px-3 py-1 text-sm
        text-foreground
        motion-safe:animate-fade-in
      "
    >
      <div className="flex items-center justify-center gap-2">
        <p role="status" className="min-w-0 wrap-anywhere">
          <span className="font-medium">Cannot reach the server.</span> Retrying{" "}
          {window.location.origin}
        </p>
        <Button
          variant="ghost"
          size="sm"
          className="px-2 text-foreground underline underline-offset-2"
          onClick={open}
        >
          Change server…
        </Button>
      </div>
      <Problem>{problem}</Problem>
    </div>
  );
}
