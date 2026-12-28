const ROWS = [0, 1, 2] as const;

/**
 * Stands in for a list of `ConnectionRow`s while it loads: a few rows of the
 * same height, drawn only once the load takes long enough to notice, and
 * `children` for assistive technology, which says what loads.
 */
export function LoadingRows({ children }: { readonly children: string }) {
  return (
    <>
      <p role="status" className="sr-only">
        {children}
      </p>
      <div aria-hidden="true" className="flex loading-late flex-col">
        {ROWS.map((row) => (
          <div key={row} className="flex items-center gap-3 px-3 py-2">
            <div className="h-8 w-8 shrink-0 rounded-md bg-secondary" />
            <div className="flex min-w-0 flex-1 flex-col">
              <div className="flex h-5 items-center">
                <div className="h-2 w-1/3 rounded-full bg-foreground/10" />
              </div>
              <div className="flex h-4 items-center">
                <div className="h-2 w-2/3 rounded-full bg-foreground/10" />
              </div>
            </div>
          </div>
        ))}
      </div>
    </>
  );
}
