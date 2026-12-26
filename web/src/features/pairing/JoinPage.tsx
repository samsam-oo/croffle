import { useId, useState, type SubmitEvent } from "react";

import { Button, Input } from "../../ui";
import { byteLength } from "../chat/text";
import type { Invitation, JoinProfile } from "../connection/types";
import { CroffleMark } from "../shell/CroffleMark";

const serverProblems = {
  limited: "Too many pairing attempts. Wait a minute and try again.",
  unavailable:
    "The server couldn’t confirm account creation. Check your connection and try again here.",
  setup: "Ask the server operator to enable member accounts, then try again.",
};

/** The engine requests the same profile for the first owner and invited members. */
export function JoinPage({ invitation }: { readonly invitation: Invitation }) {
  const [displayName, setDisplayName] = useState("");
  const [handle, setHandle] = useState("");
  const [submitted, setSubmitted] = useState<JoinProfile | null>(null);
  const hint = useId();
  const nameError = useId();
  const problemId = useId();
  const { busy, problem } = invitation;
  const name = displayName.trim();
  const username = handle.trim().replace(/^@/, "").toLowerCase();
  const valid = /^[a-z0-9_]{3,32}$/.test(username);
  const invalidName =
    name.length > 80 || byteLength(name) > 80 || /\p{Cc}/u.test(name);
  const taken = problem === "username" && submitted?.username === username;
  const retry = problem === "unavailable" || problem === "setup";
  let message = null;
  if (taken) {
    message = "That username is taken. Choose another username.";
  } else if (problem === "profile") {
    if (submitted?.username === username && submitted.name === name) {
      message = "Check your display name and username and try again.";
    }
  } else if (problem !== null && problem !== "username") {
    message = serverProblems[problem];
  }
  const disabled = busy || !valid || !name || invalidName || taken;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (disabled) return;
    const profile = { username, name };
    setSubmitted(profile);
    invitation.submit(profile);
  };

  return (
    <main
      className="
        flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div className="m-auto flex w-full pairing-width flex-col gap-6">
        <CroffleMark />
        <div className="flex flex-col gap-2">
          <h1 className="text-2xl font-semibold tracking-tight">
            Create your account
          </h1>
          <p className="text-base wrap-anywhere text-muted-foreground">
            Choose how people on {window.location.host} will see you. This
            device will be paired with your new account.
          </p>
        </div>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <label className="flex flex-col gap-2 text-sm font-medium">
            Display name
            <Input
              value={displayName}
              required
              autoComplete="off"
              disabled={busy}
              aria-invalid={invalidName}
              aria-describedby={invalidName ? nameError : undefined}
              onChange={(event) => {
                setDisplayName(event.target.value);
              }}
            />
          </label>
          {invalidName ? (
            <p id={nameError} role="alert" className="text-sm text-destructive">
              Use at most 80 bytes for the display name, without control
              characters.
            </p>
          ) : null}
          <div className="flex flex-col gap-2">
            <label className="flex flex-col gap-2 text-sm font-medium">
              Username
              <Input
                value={handle}
                required
                placeholder="@username"
                autoComplete="off"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                disabled={busy}
                aria-invalid={taken || (handle !== "" && !valid)}
                aria-describedby={taken ? `${hint} ${problemId}` : hint}
                onChange={(event) => {
                  setHandle(event.target.value);
                }}
              />
            </label>
            <p id={hint} className="text-sm text-muted-foreground">
              3–32 letters (a–z), digits or underscores
            </p>
          </div>
          {message === null ? null : (
            <p id={problemId} role="alert" className="text-sm text-destructive">
              {message}
            </p>
          )}
          <p className="text-sm text-muted-foreground">
            This link expires five minutes after it was created.
          </p>
          <div className="flex flex-wrap gap-3">
            <Button
              type="submit"
              className="flex-1"
              disabled={disabled}
              aria-live="polite"
            >
              {busy
                ? "Creating account…"
                : retry
                  ? "Try again"
                  : "Create account"}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={invitation.cancel}
            >
              Cancel
            </Button>
          </div>
        </form>
      </div>
    </main>
  );
}
