import { type KeyboardEvent, useId, useRef, useState } from "react";

import { t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { ASKING_ID, botPanelHref } from "../settings/botPanels";
import { Confirm } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import {
  ASKING_MODES,
  type AskingMode,
  forgetAnswers,
  isAskingMode,
} from "./askingMode";
import { errorCode } from "./names";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

const MODE_LABELS: Readonly<Record<AskingMode, PlainKey>> = {
  autonomous: "policies.asking.autonomous",
  balanced: "policies.asking.balanced",
  collaborative: "policies.asking.collaborative",
};

/**
 * Deletes every answer the bot remembers, after asking for confirmation.
 * The focus returns to the button that asked; Escape keeps the answers.
 */
function ForgetRow({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const [asked, setAsked] = useState(false);
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const busy = state === "busy";

  const close = () => {
    setAsked(false);
    opener.current?.focus();
  };
  const forget = () => {
    close();
    setProblem(null);
    setState("busy");
    forgetAnswers(engineKey, botId).then(
      () => {
        setState("done");
      },
      (error: unknown) => {
        setState("idle");
        switch (errorCode(error)) {
          case "invalid":
            setProblem("policies.asking.forget.refused");
            break;
          case "limited":
            setProblem("policies.asking.forget.limited");
            break;
          default:
            setProblem("policies.asking.forget.unreachable");
        }
      },
    );
  };

  /** On both the button and what it opened, as either may have the focus. */
  const escape = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape" && asked) {
      event.preventDefault();
      close();
    }
  };

  return (
    <>
      <SettingsRow
        label={t("policies.asking.remembered")}
        description={
          <span role="status" aria-label={t("policies.asking.remembered")}>
            {busy
              ? t("policies.asking.forgetting")
              : state === "done"
                ? t("policies.asking.forgotten")
                : ""}
          </span>
        }
        control={
          <Button
            ref={opener}
            size="sm"
            variant="secondary"
            aria-expanded={asked}
            aria-controls={asked ? panelId : undefined}
            // Not `disabled`, which would drop the focus it just got back.
            aria-disabled={busy}
            data-settings-escape={asked ? "" : undefined}
            onKeyDown={escape}
            onClick={() => {
              if (!busy) {
                setProblem(null);
                setState("idle");
                setAsked(!asked);
              }
            }}
          >
            <span className="relative">
              {/* On a phone the row's own label beside it says the rest. */}
              {tx("policies.asking.forget", {
                answers: (
                  <span className="max-sm:sr-only">
                    {t("policies.asking.forget.answers")}
                  </span>
                ),
              })}
            </span>
          </Button>
        }
      />
      {asked ? (
        <div
          id={panelId}
          data-settings-escape=""
          onKeyDown={escape}
          className="mx-3 mb-2 rounded-lg bg-surface-sunken p-3"
        >
          <Confirm
            question={t("policies.asking.forget.question")}
            confirm={t("policies.asking.forget.confirm")}
            keep={t("policies.asking.forget.keep")}
            destructive
            busy={false}
            onConfirm={forget}
            onKeep={close}
          />
        </div>
      ) : null}
      {problem === null ? null : (
        <div className="px-3 pb-2">
          <Problem onRetry={forget}>{t(problem)}</Problem>
        </div>
      )}
    </>
  );
}

/**
 * The Asking section of a bot's settings: how often it asks the user a
 * question, whatever its approvals are, and forgetting the answers it
 * remembers. A mode is saved at once; there is no Save button.
 */
export function Asking({
  settings,
  engineKey,
  botId,
}: {
  readonly settings: PolicySettings<AskingMode>;
  readonly engineKey: string;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const mode = shownPolicy(snapshot, botId);
  return (
    <SettingsSection
      id={ASKING_ID}
      href={botPanelHref(botId, ASKING_ID)}
      title={t("policies.asking")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("policies.asking.name"),
          unavailable: t("policies.asking.unavailable"),
          stale: t("policies.asking.stale"),
          missing: t("policies.asking.missing"),
        }}
      />
      {mode === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label={t("policies.asking.mode")}
            control={
              <SettingsSelect
                aria-label={t("policies.asking.mode")}
                value={mode}
                options={ASKING_MODES.map((value) => ({
                  value,
                  label: t(MODE_LABELS[value]),
                }))}
                onValueChange={(value) => {
                  if (isAskingMode(value)) {
                    store.change(botId, value);
                  }
                }}
              />
            }
          />
          <ForgetRow engineKey={engineKey} botId={botId} />
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}
