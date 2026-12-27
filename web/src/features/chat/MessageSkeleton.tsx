function Incoming({ short }: { short?: boolean }) {
  return (
    <div
      className={`
        flex gap-2 pr-8
        sm:gap-3 sm:pr-24
      `}
    >
      <div className="mt-1 h-8 w-8 shrink-0 rounded-full bg-muted" />
      <div
        className={`
          flex w-full flex-col gap-3 rounded-2xl bg-bubble-other px-3 py-4
          max-lg:rounded-tl-md
          lg:px-4
        `}
      >
        <div className="h-2 rounded-full bg-foreground/10" />
        {!short && <div className="h-2 w-5/6 rounded-full bg-foreground/10" />}
        <div className="h-2 w-1/2 rounded-full bg-foreground/10" />
      </div>
    </div>
  );
}

function Outgoing() {
  return (
    <div
      className={`
        rounded-2xl bg-muted px-3 py-4
        max-lg:rounded-tr-md
        lg:px-4
      `}
    >
      <div className="h-2 rounded-full bg-foreground/10" />
    </div>
  );
}

export function MessageSkeleton() {
  return (
    <div
      aria-hidden="true"
      className={`
        pointer-events-none absolute inset-0 flex items-end overflow-clip px-3
        sm:px-6
      `}
    >
      <div
        className={`
          mx-auto flex w-full thread-width flex-col gap-4 py-3
          sm:gap-6
        `}
      >
        <div className="w-5/6">
          <Incoming short />
        </div>
        <div className="w-1/2 self-end">
          <Outgoing />
        </div>
        <Incoming />
        <div className="w-1/3 self-end">
          <Outgoing />
        </div>
      </div>
    </div>
  );
}
