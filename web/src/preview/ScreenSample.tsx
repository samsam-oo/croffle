/**
 * Design preview only: a static stand-in for a node's live screen, drawn
 * with tokens. No VNC, no socket, no request; ScreenViewer loads it lazily
 * behind `import.meta.env.DEV`, so it never reaches a production build.
 *
 * Sized for the smallest viewport (about 210 by 118 pixels): three short
 * lines that never wrap, on a window that fills a padded backdrop.
 */
export function ScreenSample() {
  return (
    <div
      role="img"
      aria-label="Sample terminal of the design preview, not a live screen"
      className="h-full w-full bg-muted p-3"
    >
      <div
        className="
          flex h-full w-full flex-col overflow-hidden rounded-xl bg-foreground
          shadow-md
        "
      >
        <div className="flex h-6 shrink-0 items-center gap-1 px-3">
          <span className="h-2 w-2 shrink-0 rounded-full bg-blocked" />
          <span className="h-2 w-2 shrink-0 rounded-full bg-waiting" />
          <span className="h-2 w-2 shrink-0 rounded-full bg-done" />
          <span className="ml-2 truncate text-xs text-background">
            Sample terminal
          </span>
        </div>
        <div
          className="
            flex min-h-0 flex-col overflow-hidden px-3 pb-2 font-mono text-xs
            whitespace-nowrap text-background
          "
        >
          <p className="shrink-0">$ ls reports</p>
          <p className="shrink-0">notes.md summary.md</p>
          <p className="flex shrink-0 items-center gap-2">
            $
            <span className="h-3 w-2 bg-background" />
          </p>
        </div>
      </div>
    </div>
  );
}
