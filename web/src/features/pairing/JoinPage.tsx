import { useId, useState, type SubmitEvent } from "react";

import { t } from "../../i18n";
import { Button, Input } from "../../ui";
import { byteLength } from "../chat/text";
import type { Invitation, JoinProfile } from "../connection/types";
import { CroffleMark } from "../shell/CroffleMark";

const serverProblems = {
  limited: "pairing.join.limited",
  unavailable: "pairing.join.unavailable",
  setup: "pairing.join.setup",
} as const;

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
    message = t("pairing.join.taken");
  } else if (problem === "profile") {
    if (submitted?.username === username && submitted.name === name) {
      message = t("pairing.join.profile");
    }
  } else if (problem !== null && problem !== "username") {
    message = t(serverProblems[problem]);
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
            {t("pairing.join.title")}
          </h1>
          <p className="text-base wrap-anywhere text-muted-foreground">
            {window.location.host}
          </p>
        </div>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          <label className="flex flex-col gap-2 text-sm font-medium">
            {t("pairing.join.name")}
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
              {t("pairing.join.nameInvalid")}
            </p>
          ) : null}
          <div className="flex flex-col gap-2">
            <label className="flex flex-col gap-2 text-sm font-medium">
              {t("pairing.join.username")}
              <Input
                value={handle}
                required
                placeholder={t("pairing.join.usernameExample")}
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
              {t("pairing.join.usernameHint")}
            </p>
          </div>
          {message === null ? null : (
            <p id={problemId} role="alert" className="text-sm text-destructive">
              {message}
            </p>
          )}
          <div className="flex flex-wrap gap-3">
            <Button
              type="submit"
              className="flex-1"
              disabled={disabled}
              aria-live="polite"
            >
              {busy
                ? t("pairing.join.creating")
                : retry
                  ? t("common.tryAgain")
                  : t("pairing.join.create")}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={invitation.cancel}
            >
              {t("pairing.cancel")}
            </Button>
          </div>
        </form>
      </div>
    </main>
  );
}
