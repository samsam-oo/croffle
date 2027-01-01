import { Check } from "lucide-react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type SubmitEvent,
} from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { useT, type PlainKey } from "../../i18n";
import { Button, SettingsGroup, SettingsSection } from "../../ui";
import { watch } from "../connection/changes";
import { useRead } from "../profile/useProfileRead";
import { botPanelHref, BROWSER_PROXY_ID } from "./botPanels";
import * as api from "./browserProxy";
import { HttpNote } from "./HttpNote";
import { Field } from "./McpServerForm";
import { Problem } from "./Problem";

/** What was typed, and the saved proxy it was typed over. */
interface Draft extends api.ProxyInput {
  readonly base: api.BrowserProxy;
}

/**
 * The saved password is never shown, and never goes to another address or
 * username: then it is entered again or dropped.
 */
function ProxyForm({
  engineKey,
  botId,
  saved,
  onSaved,
}: {
  readonly engineKey: string;
  readonly botId: number;
  /** The newest one the engine told, also while another is typed. */
  readonly saved: api.BrowserProxy;
  readonly onSaved: (proxy: api.BrowserProxy) => void;
}) {
  const t = useT();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [status, setStatus] = useState<"idle" | "saving" | "saved">("idle");
  const [problem, setProblem] = useState<api.ProxyProblem | null>(null);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  const serverField = useRef<HTMLInputElement>(null);
  const usernameField = useRef<HTMLInputElement>(null);
  const passwordField = useRef<HTMLInputElement>(null);

  const saving = status === "saving";
  const { server, username, password } = draft ?? { ...saved, password: "" };
  const changed =
    server !== saved.server || username !== saved.username || password !== "";
  const base = draft?.base ?? saved;
  const stale =
    !saving &&
    (base.server !== saved.server ||
      base.username !== saved.username ||
      base.hasPassword !== saved.hasPassword);
  const address = api.proxyServer(server);
  const removing = server.trim() === "" && saved.server !== "";
  const moved =
    !("server" in address) ||
    address.server !== saved.server ||
    username !== saved.username;

  const edit = (change: Partial<api.ProxyInput>) => {
    setDraft({
      base,
      server,
      username,
      password,
      ...change,
    });
    setStatus("idle");
    setProblem(null);
    setFailure(null);
  };

  const refuse = (found: api.ProxyProblem) => {
    setProblem(found);
    const fields = {
      server: serverField,
      username: usernameField,
      password: passwordField,
    };
    fields[found.field].current?.focus();
  };

  const submit = async (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saving || stale || !changed) return;
    if ("key" in address) {
      refuse({ field: "server", key: address.key });
      return;
    }
    if (address.server === "" && !removing) {
      refuse({ field: "server", key: "settings.browserProxy.invalid.address" });
      return;
    }
    const next = removing
      ? { server: "", username: "", password: "" }
      : { server: address.server, username, password };
    const found = api.credentialsProblem(next);
    if (found !== null) {
      refuse(found);
      return;
    }
    setStatus("saving");
    setFailure(null);
    try {
      onSaved(
        await api.saveProxy(
          engineKey,
          botId,
          moved || password !== ""
            ? next
            : { server: next.server, username: next.username },
        ),
      );
      setDraft(null);
      setStatus("saved");
    } catch (error) {
      setFailure(api.saveFailure(error));
      setStatus("idle");
    }
  };

  const problemOf = (field: keyof api.ProxyInput) =>
    problem?.field === field ? t(problem.key) : null;
  const shared = {
    autoComplete: "off",
    autoCapitalize: "none",
    autoCorrect: "off",
    spellCheck: false,
    enterKeyHint: "done",
    // Read-only, not disabled, while it is sent: the focus stays put.
    readOnly: saving,
    "data-1p-ignore": true,
    "data-lpignore": "true",
  } as const;

  return (
    <form
      noValidate
      aria-label={t("settings.item.browserProxy")}
      aria-busy={saving || undefined}
      onSubmit={(event) => {
        void submit(event);
      }}
      className="flex min-w-0 flex-col gap-4 px-5 py-4"
    >
      <HttpNote />
      <Field
        {...shared}
        ref={serverField}
        label={t("settings.browserProxy.address")}
        help={t(
          removing
            ? "settings.browserProxy.address.removes"
            : "settings.browserProxy.address.hint",
        )}
        problem={problemOf("server")}
        inputMode="url"
        placeholder="http://proxy.example.com:8080"
        value={server}
        onChange={(event) => {
          edit({ server: event.target.value });
        }}
      />
      <Field
        {...shared}
        ref={usernameField}
        label={t("settings.browserProxy.username")}
        problem={problemOf("username")}
        value={username}
        onChange={(event) => {
          edit({ username: event.target.value });
        }}
      />
      <Field
        {...shared}
        ref={passwordField}
        type="password"
        label={t("settings.browserProxy.password")}
        help={
          !saved.hasPassword || removing
            ? undefined
            : t(
                moved
                  ? "settings.browserProxy.password.moved"
                  : "settings.browserProxy.password.saved",
              )
        }
        problem={problemOf("password")}
        value={password}
        onChange={(event) => {
          edit({ password: event.target.value });
        }}
      />
      {stale ? (
        <div role="alert" className="flex flex-wrap items-center gap-2 text-sm">
          <p>{t("settings.browserProxy.stale")}</p>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setDraft(null);
              setProblem(null);
              setFailure(null);
            }}
          >
            {t("profile.stale.reload")}
          </Button>
        </div>
      ) : null}
      <Problem>{failure === null ? null : t(failure)}</Problem>
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" disabled={saving || stale || !changed}>
          {t(
            saving
              ? "settings.browserProxy.saving"
              : "settings.browserProxy.save",
          )}
        </Button>
        <span
          role="status"
          className="flex items-center gap-1 text-sm text-muted-foreground"
        >
          {status === "saved" ? (
            <>
              <Check aria-hidden="true" className="size-4" />
              {t("settings.browserProxy.saved")}
            </>
          ) : null}
        </span>
      </div>
    </form>
  );
}

/** On a bot's settings page: the proxy its browser connects through. */
export function BotBrowserProxy({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const t = useT();
  const load = useCallback(
    () => api.loadProxy(engineKey, botId),
    [engineKey, botId],
  );
  const { data, failure, refresh, accept } = useRead(load, null);
  useEffect(
    () => watch(engineKey, [RpcMethod.BOT_PROFILE], refresh),
    [engineKey, refresh],
  );
  return (
    <SettingsSection
      id={BROWSER_PROXY_ID}
      title={t("settings.item.browserProxy")}
      href={botPanelHref(botId, BROWSER_PROXY_ID)}
      busy={data === undefined && failure === null}
      description={t("settings.browserProxy.hint")}
    >
      <SettingsGroup>
        {failure === null ? null : (
          <div className="px-5 py-4">
            <Problem onRetry={refresh}>
              {t("settings.browserProxy.loadFailed")}
            </Problem>
          </div>
        )}
        {data !== undefined ? (
          <ProxyForm
            engineKey={engineKey}
            botId={botId}
            saved={data}
            onSaved={accept}
          />
        ) : failure === null ? (
          <p className="loading-late px-5 py-4 text-sm text-muted-foreground">
            {t("common.loading")}
          </p>
        ) : null}
      </SettingsGroup>
    </SettingsSection>
  );
}
