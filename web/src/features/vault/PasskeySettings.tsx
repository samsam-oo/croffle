import { useEffect, useRef, useState } from "react";

import { Button, SettingsGroup, SettingsRow, SettingsSection } from "../../ui";
import { Problem } from "../settings/Problem";
import {
  passkeyStatus,
  registerPasskey,
  removePasskey,
  supportsPasskeys,
  type PasskeyStatus,
} from "./Passkey";

export function PasskeySettings({ engineKey }: { readonly engineKey: string }) {
  const [status, setStatus] = useState<PasskeyStatus>();
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const active = useRef<AbortController | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    void passkeyStatus(engineKey, signal).then(
      (result) => {
        if (!signal.aborted) {
          setProblem(null);
          setStatus(result);
        }
      },
      () => {
        if (!signal.aborted) setProblem("Could not check passkey settings.");
      },
    );
    return () => {
      controller.abort();
      active.current?.abort();
      active.current = null;
    };
  }, [engineKey, attempt]);

  const supported = supportsPasskeys();
  const address = status?.origin ?? "";
  const enrolled = address !== "";
  const anotherAddress = enrolled && address !== window.location.origin;

  async function change() {
    if (active.current) return;
    const controller = new AbortController();
    active.current = controller;
    const { signal } = controller;
    setBusy(true);
    setProblem(null);
    try {
      const update = enrolled ? removePasskey : registerPasskey;
      const result = await update(engineKey, signal);
      if (!signal.aborted) setStatus(result);
    } catch {
      if (!signal.aborted) {
        setStatus(undefined);
        setProblem(
          "Could not confirm the change. Check your passkey and refresh the status.",
        );
      }
    } finally {
      if (!signal.aborted) {
        active.current = null;
        setBusy(false);
      }
    }
  }

  let detail =
    "Keep access to your passkey. All paired devices will need it for approvals and to remove it.";
  if (anotherAddress) {
    detail = `Use the original croffle address: ${address}`;
  } else if (!supported) {
    detail =
      "Open croffle in a paired browser that supports passkeys, using an HTTPS domain or localhost.";
  } else if (enrolled) {
    detail =
      "Removing this passkey turns off verification on all paired devices.";
  }
  return (
    <SettingsSection
      id="vault-passkeys"
      href="/settings/vault/items/vault-passkeys"
      title="Passkeys"
      busy={busy || (!status && !problem)}
      description="Verify unlocks, key rotation, secure forms, automatic grants and expanded provider access in croffle. This doesn’t sign you in to other sites or stop existing automatic fills."
    >
      <SettingsGroup>
        <SettingsRow
          label={
            status
              ? enrolled
                ? "Passkey required"
                : "No passkey added"
              : "Secure form approvals"
          }
          description={detail}
          control={
            status && supported && !anotherAddress ? (
              <Button
                variant={enrolled ? "outline" : "default"}
                disabled={busy}
                onClick={() => {
                  void change();
                }}
              >
                {busy
                  ? "Verifying…"
                  : enrolled
                    ? "Remove passkey"
                    : "Add passkey"}
              </Button>
            ) : null
          }
        />
      </SettingsGroup>
      <Problem
        onRetry={() => {
          setAttempt((value) => value + 1);
        }}
      >
        {problem}
      </Problem>
    </SettingsSection>
  );
}
