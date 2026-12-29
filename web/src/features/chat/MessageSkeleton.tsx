import { Lane } from "./Lane";

function Incoming({ named, short }: { named: boolean; short?: boolean }) {
  return (
    <div
      className={`
        flex gap-2 pr-8
        sm:gap-3 sm:pr-24
        lg:gap-2 lg:pr-10
      `}
    >
      <Lane named={named}>
        <div
          className={`
            mt-1 h-8 rounded-full bg-muted
            lg:mt-0 lg:h-6
          `}
        />
      </Lane>
      <div
        className={`
          flex w-full flex-col gap-3 rounded-2xl bg-bubble-other px-3 py-4
          max-lg:rounded-tl-md
          lg:rounded-xl lg:px-4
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
        rounded-2xl bg-bubble-self px-3 py-4
        max-lg:rounded-tr-md
        lg:rounded-xl lg:px-4
      `}
    >
      <div className="h-2 rounded-full bg-foreground/10" />
    </div>
  );
}

/** Stands for messages that load, `named` as in a chat of several bots. */
export function MessageSkeleton({ named }: { named: boolean }) {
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
          lg:pb-8
        `}
      >
        <div className="w-5/6">
          <Incoming named={named} short />
        </div>
        <div className="w-1/2 self-end">
          <Outgoing />
        </div>
        <Incoming named={named} />
        <div className="w-1/3 self-end">
          <Outgoing />
        </div>
      </div>
    </div>
  );
}
