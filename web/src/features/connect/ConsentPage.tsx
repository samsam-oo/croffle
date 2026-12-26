import { useEffect, useRef, useState } from "react";

import { Button } from "../../ui";
import { Problem } from "../settings/Problem";
import { CroffleMark } from "../shell/CroffleMark";
import { ConsentForm } from "./ConsentForm";
import {
  answer,
  explain,
  inspect,
  type ConnectingApp,
  type Decision,
  type Failure,
} from "./consent";

type State =
  | { readonly step: "loading" }
  | { readonly step: "failed"; readonly failure: Failure }
  | {
      readonly step: "ready";
      readonly app: ConnectingApp;
      readonly sending: boolean;
      readonly problem: string | null;
    }
  | { readonly step: "done"; readonly app: ConnectingApp };

function title(state: State): string {
  switch (state.step) {
    case "ready":
      return `Connect ${state.app.name}?`;
    case "done":
      return `Returning to ${state.app.name}`;
    default:
      return "An app wants to connect";
  }
}

/**
 * Asks the owner whether an app may connect to one of the bots, for the
 * `#connect=` request this page was opened with. Key it by the device key:
 * another device starts over, with nothing kept from the one before.
 */
export function ConsentPage({
  deviceKey,
  request,
  onLeave,
  onClose,
}: {
  /** Empty while the stored key loads. */
  readonly deviceKey: string;
  readonly request: string;
  /** Takes the browser to the app's address with the answer. */
  readonly onLeave: (url: string) => void;
  /** Drops the request and opens the chats instead. */
  readonly onClose: () => void;
}) {
  const [state, setState] = useState<State>({ step: "loading" });
  const [attempt, setAttempt] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const { step } = state;

  useEffect(() => {
    if (deviceKey === "") {
      return;
    }
    let current = true;
    inspect(deviceKey, request).then(
      (app) => {
        if (current) {
          setState({ step: "ready", app, sending: false, problem: null });
        }
      },
      (error: unknown) => {
        if (current) {
          setState({ step: "failed", failure: explain(error) });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [deviceKey, request, attempt]);

  // Each step replaces the one that had the focus.
  useEffect(() => {
    heading.current?.focus();
  }, [step]);

  const decide = async (app: ConnectingApp, decision: Decision) => {
    setState({ step: "ready", app, sending: true, problem: null });
    let url: string;
    try {
      url = await answer(deviceKey, request, decision, app.callback);
    } catch (error) {
      const failure = explain(error, true);
      setState(
        failure.ended
          ? { step: "failed", failure }
          : {
              step: "ready",
              app,
              sending: false,
              problem: failure.message,
            },
      );
      return;
    }
    setState({ step: "done", app });
    onLeave(url);
  };

  return (
    <main
      className="
        flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div
        className="
          m-auto flex w-full pairing-width flex-col gap-6
          motion-safe:animate-rise-in
        "
      >
        <CroffleMark />
        <h1
          ref={heading}
          tabIndex={-1}
          className="
            text-2xl font-semibold tracking-tight wrap-anywhere
            focus:outline-none
          "
        >
          {title(state)}
        </h1>
        {state.step === "loading" ? (
          <p role="status" className="text-base text-muted-foreground">
            Checking the request…
          </p>
        ) : null}
        {state.step === "failed" ? (
          <Problem
            onRetry={
              state.failure.ended
                ? undefined
                : () => {
                    setState({ step: "loading" });
                    setAttempt(attempt + 1);
                  }
            }
          >
            {state.failure.message}
          </Problem>
        ) : null}
        {state.step === "ready" ? (
          <ConsentForm
            app={state.app}
            sending={state.sending}
            problem={state.problem}
            onDecide={(decision) => {
              void decide(state.app, decision);
            }}
          />
        ) : null}
        {state.step === "done" ? (
          <p className="text-base text-muted-foreground">
            Your answer was sent. If the app does not open, go back to it
            yourself; you can close this page.
          </p>
        ) : null}
        {state.step === "failed" || state.step === "done" ? (
          <Button variant="secondary" onClick={onClose} className="self-start">
            Open croffle
          </Button>
        ) : null}
      </div>
    </main>
  );
}
