import { Check, ChevronRight } from "lucide-react";
import { useEffect, useId, useMemo, useState } from "react";

import {
  Button,
  cn,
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
  type Federation,
} from "../connection/federation";
import { RequestError } from "../connection/http";
import { validDomain } from "../people/address";
import { Problem } from "./Problem";

export const FEDERATION_ID = "federation";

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

function DomainList({
  label,
  help,
  placeholder,
  value,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly help: string;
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
      <p id={`${id}-hint`} className="text-sm text-muted-foreground">
        {help}
      </p>
      <Textarea
        id={id}
        aria-describedby={`${id}-hint`}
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
  const domainId = useId();
  const accessId = useId();
  const [saved, setSaved] = useState(() => fields(initial));
  const [draft, setDraft] = useState(saved);
  const [pinned, setPinned] = useState(initial.enabled);
  const [expanded, setExpanded] = useState(false);
  const [status, setStatus] = useState<"idle" | "saving" | "saved">("idle");
  const [error, setError] = useState<string | null>(null);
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
      ? "Check domains"
      : allowed.length === 0 && blocked.length === 0
        ? "Everyone"
        : [
            allowed.length ? `${String(allowed.length)} allowed` : null,
            blocked.length ? `${String(blocked.length)} blocked` : null,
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

  async function apply() {
    const domain = draft.domain.trim();
    if (!validDomain(domain)) {
      setError("Enter a lowercase domain without https:// or a path.");
      return;
    }
    if (allowed === null || blocked === null) {
      setExpanded(true);
      setError("Use one lowercase domain per line, without URLs or wildcards.");
      return;
    }
    setStatus("saving");
    setError(null);
    try {
      const next = fields(
        await setFederation(engineKey, {
          enabled: draft.enabled,
          domain,
          allowed,
          blocked,
        }),
      );
      setSaved(next);
      setDraft(next);
      if (next.enabled) setPinned(true);
      setExpanded(false);
      setStatus("saved");
    } catch (cause) {
      setStatus("idle");
      const code = cause instanceof RequestError ? cause.status : 0;
      setError(
        code === 409
          ? "This domain is permanent. Reopen Federation to reload it."
          : code === 403
            ? "Only an owner or admin can change federation."
            : code === 413
              ? "Shorten the domain lists."
              : code === 400
                ? "Check the public domain and access lists."
                : "Could not confirm the change. Try again.",
      );
    }
  }

  return (
    <SettingsPage
      title="Federation"
      action={
        changed ? (
          <Button
            disabled={saving}
            onClick={() => {
              void apply();
            }}
          >
            {saving ? "Applying…" : "Apply policy"}
          </Button>
        ) : status === "saved" ? (
          <span
            role="status"
            className="flex items-center gap-1 text-sm text-muted-foreground"
          >
            <Check aria-hidden="true" className="size-4" /> Saved
          </span>
        ) : undefined
      }
    >
      <SettingsSection
        id={FEDERATION_ID}
        description={
          <p className="px-2">
            Other servers can keep copies of shared messages.
          </p>
        }
      >
        <Problem>{error}</Problem>
        <SettingsGroup>
          <SettingsRow
            label="Enable federation"
            description="Chat with friends on other servers."
            control={
              <Switch
                label="Enable federation"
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
            {pinned || !draft.enabled ? (
              <dl className="grid settings-row items-center px-3 py-2">
                <div className="flex items-baseline gap-4 text-base">
                  <dt className="shrink-0 font-medium">Public domain</dt>
                  <dd
                    dir="ltr"
                    className="
                      min-w-0 flex-1 text-right wrap-anywhere
                      text-muted-foreground
                    "
                  >
                    {saved.domain}
                  </dd>
                </div>
              </dl>
            ) : (
              <div className="flex min-w-0 flex-col gap-1 px-3 py-2">
                <label htmlFor={domainId} className="text-base font-medium">
                  Public domain
                </label>
                <p
                  id={`${domainId}-hint`}
                  className="text-sm text-muted-foreground"
                >
                  Use your HTTPS domain. It’s permanent once enabled.
                </p>
                <Input
                  id={domainId}
                  aria-describedby={`${domainId}-hint`}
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
            )}
            <Button
              variant="ghost"
              aria-label="Domain access"
              aria-expanded={expanded}
              aria-controls={expanded ? accessId : undefined}
              aria-describedby={`${accessId}-summary`}
              className="
                w-full justify-start gap-2 rounded-xl px-3 text-left text-base
                whitespace-normal text-foreground
                hover:bg-secondary
              "
              onClick={() => {
                setExpanded(!expanded);
              }}
            >
              <span
                className="
                  flex settings-row min-w-0 flex-1 flex-col justify-center py-2
                "
              >
                <span className="flex items-baseline gap-4">
                  <span className="shrink-0">Domain access</span>
                  <span
                    id={`${accessId}-summary`}
                    className="
                      min-w-0 flex-1 text-right text-sm font-normal
                      wrap-anywhere text-muted-foreground
                    "
                  >
                    {summary}
                  </span>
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
                className="flex min-w-0 flex-col gap-3 px-3 py-2"
              >
                <DomainList
                  label="Allowed domains"
                  help="One per line. Leave empty to allow all."
                  placeholder="friends.example.com"
                  value={draft.allowed}
                  disabled={saving}
                  onChange={(allowed) => {
                    edit({ allowed });
                  }}
                />
                <DomainList
                  label="Blocked domains"
                  help="Blocks override the allowed list."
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
    </SettingsPage>
  );
}

export function FederationPage({ engineKey }: { readonly engineKey: string }) {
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
    <SettingsPage title="Federation">
      <SettingsSection
        busy={!failed}
        description={failed ? undefined : "Loading policy…"}
      >
        <Problem
          onRetry={() => {
            setFailed(false);
          }}
        >
          {failed ? "Could not load federation settings." : null}
        </Problem>
      </SettingsSection>
    </SettingsPage>
  );
}
