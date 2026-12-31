import { Check, ChevronRight } from "lucide-react";
import { useEffect, useId, useMemo, useState } from "react";

import { listFormat, t, useT, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  Switch,
  Textarea,
} from "../../ui";
import {
  getFederation,
  setFederation,
  unconfirmed,
  type Federation,
  type Relations,
} from "../connection/federation";
import { RequestError } from "../connection/http";
import { validDomain } from "../people/address";
import { Problem } from "./Problem";

export const FEDERATION_ID = "federation";

const domainRow = "flex settings-row items-center py-2";
const domainColumns = "flex min-w-0 flex-1 items-baseline gap-4 text-base";
const domainValue =
  "min-w-0 flex-1 text-right font-normal wrap-anywhere text-muted-foreground";

function fields({ enabled, domain, allowed, blocked }: Federation) {
  return {
    enabled,
    domain,
    allowed: allowed.join("\n"),
    blocked: blocked.join("\n"),
  };
}

function domains(lines: string) {
  const entries = lines
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  return entries.every(validDomain) ? entries : null;
}

const effectList = listFormat({ type: "conjunction" });

function lost({ friends, requests, chats }: Relations): string {
  const effects = [
    friends > 0 && t("settings.federation.ends.friends", { count: friends }),
    requests > 0 && t("settings.federation.ends.requests", { count: requests }),
    chats > 0 && t("settings.federation.ends.chats", { count: chats }),
  ].filter((effect) => effect !== false);
  const ends = t("settings.federation.ends", { effects: effectList(effects) });
  return chats > 0
    ? `${ends} ${t("settings.federation.ends.messagesStay")}`
    : ends;
}

/** The text for what the engine said, by its HTTP status. */
function refusal(status: number): PlainKey {
  switch (status) {
    case 409:
      return "settings.federation.problem.changed";
    case 403:
      return "settings.federation.problem.access";
    case 413:
      return "settings.federation.problem.tooLong";
    case 400:
      return "settings.federation.problem.refused";
    default:
      return "settings.federation.problem.unconfirmed";
  }
}

function ConfirmDomain({
  ends,
  saving,
  onConfirm,
  onCancel,
}: {
  readonly ends: Relations | null;
  readonly saving: boolean;
  readonly onConfirm: () => void;
  readonly onCancel: () => void;
}) {
  const t = useT();
  return (
    <Dialog
      open={ends !== null}
      onOpenChange={() => {
        if (!saving) onCancel();
      }}
    >
      <DialogContent
        aria-busy={saving}
        closeDisabled={saving}
        closeLabel={t("common.close")}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t("settings.federation.change.question")}</DialogTitle>
          <DialogDescription>{ends && lost(ends)}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary" disabled={saving}>
              {t("settings.cancel")}
            </Button>
          </DialogClose>
          <Button variant="destructive" disabled={saving} onClick={onConfirm}>
            {t(
              saving
                ? "settings.federation.changing"
                : "settings.federation.change",
            )}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function DomainList({
  label,
  help,
  placeholder,
  value,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly help?: string;
  readonly placeholder: string;
  readonly value: string;
  readonly disabled: boolean;
  readonly onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <label htmlFor={id} className="text-base font-medium">
        {label}
      </label>
      {help === undefined ? null : (
        <p id={`${id}-hint`} className="text-sm text-muted-foreground">
          {help}
        </p>
      )}
      <Textarea
        id={id}
        aria-describedby={help === undefined ? undefined : `${id}-hint`}
        rows={2}
        className="min-h-16"
        placeholder={placeholder}
        autoCapitalize="none"
        autoComplete="off"
        spellCheck={false}
        disabled={disabled}
        value={value}
        onChange={(event) => {
          onChange(event.currentTarget.value);
        }}
      />
    </div>
  );
}

/** Never open the server to everyone while an admin is editing the allow list. */
function Policy({
  engineKey,
  initial,
}: {
  readonly engineKey: string;
  readonly initial: Federation;
}) {
  const t = useT();
  const domainId = useId();
  const accessId = useId();
  const [saved, setSaved] = useState(() => fields(initial));
  const [draft, setDraft] = useState(saved);
  const [ends, setEnds] = useState<Relations | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [status, setStatus] = useState<"idle" | "saving" | "saved">("idle");
  const [error, setError] = useState<PlainKey | null>(null);
  const saving = status === "saving";
  const configured = saved.domain !== "";
  const changed =
    draft.enabled !== saved.enabled ||
    draft.domain !== saved.domain ||
    draft.allowed !== saved.allowed ||
    draft.blocked !== saved.blocked;
  const allowed = useMemo(() => domains(draft.allowed), [draft.allowed]);
  const blocked = useMemo(() => domains(draft.blocked), [draft.blocked]);
  const summary =
    allowed === null || blocked === null
      ? t("settings.federation.access.check")
      : allowed.length === 0 && blocked.length === 0
        ? t("settings.federation.access.everyone")
        : [
            allowed.length
              ? t("settings.federation.access.allowed", {
                  count: allowed.length,
                })
              : null,
            blocked.length
              ? t("settings.federation.access.blocked", {
                  count: blocked.length,
                })
              : null,
          ]
            .filter(Boolean)
            .join(" · ");

  function edit(change: Partial<typeof draft>) {
    // Turning off before the first setup cancels the whole unsaved policy.
    if (change.enabled === false && !saved.enabled) {
      setDraft(saved);
      setExpanded(false);
    } else {
      setDraft({ ...draft, ...change });
    }
    setStatus("idle");
    setError(null);
  }

  async function apply(confirm: boolean) {
    const domain = draft.domain.trim();
    if (!validDomain(domain)) {
      setError("settings.federation.problem.domain");
      return;
    }
    if (allowed === null || blocked === null) {
      setExpanded(true);
      setError("settings.federation.problem.lists");
      return;
    }
    setStatus("saving");
    setError(null);
    try {
      const next = fields(
        await setFederation(
          engineKey,
          { enabled: draft.enabled, domain, allowed, blocked },
          {
            ...(configured && domain !== saved.domain
              ? { from: saved.domain }
              : {}),
            ...(confirm ? { confirm } : {}),
          },
        ),
      );
      setSaved(next);
      setDraft(next);
      setEnds(null);
      setExpanded(false);
      setStatus("saved");
    } catch (cause) {
      setStatus("idle");
      const relations = unconfirmed(cause);
      setEnds(relations);
      if (relations !== null) return;
      setError(refusal(cause instanceof RequestError ? cause.status : 0));
    }
  }

  return (
    <SettingsPage
      title={t("settings.page.federation")}
      description={t("people.federation.description")}
      action={
        changed ? (
          <Button
            disabled={saving}
            onClick={() => {
              void apply(false);
            }}
          >
            {t(
              saving
                ? "settings.federation.applying"
                : "settings.federation.apply",
            )}
          </Button>
        ) : status === "saved" ? (
          <span
            role="status"
            className="flex items-center gap-1 text-sm text-muted-foreground"
          >
            <Check aria-hidden="true" className="size-4" />{" "}
            {t("settings.federation.saved")}
          </span>
        ) : undefined
      }
    >
      <SettingsSection id={FEDERATION_ID}>
        <Problem>{error === null ? null : t(error)}</Problem>
        <SettingsGroup>
          <SettingsRow
            label={t("settings.federation.enable")}
            control={
              <Switch
                label={t("settings.federation.enable")}
                checked={draft.enabled}
                disabled={saving}
                onCheckedChange={(enabled) => {
                  edit({ enabled });
                }}
              />
            }
          />
        </SettingsGroup>
      </SettingsSection>
      {draft.enabled || configured ? (
        <SettingsSection>
          <SettingsGroup>
            <div className="flex min-w-0 flex-col gap-1 px-3 py-2">
              <label htmlFor={domainId} className="text-base font-medium">
                {t("settings.federation.domain")}
              </label>
              <Input
                id={domainId}
                placeholder="chat.example.com"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
                disabled={saving}
                value={draft.domain}
                onChange={(event) => {
                  edit({ domain: event.currentTarget.value });
                }}
              />
            </div>
            <div aria-hidden="true" className="mx-3 border-t border-border" />
            <Button
              variant="ghost"
              aria-expanded={expanded}
              aria-controls={expanded ? accessId : undefined}
              className="
                w-full justify-start gap-2 rounded-2xl px-3 text-left
                whitespace-normal text-foreground
                hover:bg-secondary
              "
              onClick={() => {
                setExpanded(!expanded);
              }}
            >
              <span className={cn(domainRow, "min-w-0 flex-1")}>
                <span className={cn(domainColumns)}>
                  {/* The space parts the two in the button's name. */}
                  <span className="shrink-0 font-medium">
                    {t("settings.federation.access")}
                  </span>{" "}
                  <span className={cn(domainValue)}>{summary}</span>
                </span>
              </span>
              <ChevronRight
                aria-hidden="true"
                className={cn(
                  "size-4 shrink-0 text-muted-foreground",
                  expanded && "rotate-90",
                )}
              />
            </Button>
            {expanded ? (
              <div
                id={accessId}
                className="flex min-w-0 flex-col gap-4 px-3 py-2"
              >
                <DomainList
                  label={t("settings.federation.allowed")}
                  help={t("settings.federation.allowed.hint")}
                  placeholder="friends.example.com"
                  value={draft.allowed}
                  disabled={saving}
                  onChange={(allowed) => {
                    edit({ allowed });
                  }}
                />
                <DomainList
                  label={t("settings.federation.blocked")}
                  placeholder="blocked.example.com"
                  value={draft.blocked}
                  disabled={saving}
                  onChange={(blocked) => {
                    edit({ blocked });
                  }}
                />
              </div>
            ) : null}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      <ConfirmDomain
        ends={ends}
        saving={saving}
        onConfirm={() => {
          void apply(true);
        }}
        onCancel={() => {
          setEnds(null);
        }}
      />
    </SettingsPage>
  );
}

export function FederationPage({ engineKey }: { readonly engineKey: string }) {
  const t = useT();
  const [initial, setInitial] = useState<Federation | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (failed) return;
    let current = true;
    void getFederation(engineKey).then(
      (settings) => {
        if (current) setInitial(settings);
      },
      () => {
        if (current) setFailed(true);
      },
    );
    return () => {
      current = false;
    };
  }, [engineKey, failed]);
  return initial !== null ? (
    <Policy initial={initial} engineKey={engineKey} />
  ) : (
    <SettingsPage
      title={t("settings.page.federation")}
      description={t("people.federation.description")}
    >
      <SettingsSection
        busy={!failed}
        description={failed ? undefined : t("settings.federation.loading")}
      >
        <Problem
          onRetry={() => {
            setFailed(false);
          }}
        >
          {failed ? t("settings.federation.loadFailed") : null}
        </Problem>
      </SettingsSection>
    </SettingsPage>
  );
}
