import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

import { t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  Checkbox,
  ConfirmButton,
  ConfirmDialog,
  DetailPage,
  DialogCancel,
  SettingsSelect,
} from "../../ui";
import { FormProblem } from "../settings/FormProblem";
import { HttpNote } from "../settings/HttpNote";
import type { Access } from "../settings/mcp";
import { AccessFields, Field as TextField } from "../settings/McpServerForm";
import {
  commonAccess,
  VaultError,
  type Change,
  type Item,
  type Provider,
  type VaultOverview,
} from "./api";
import { changedValues, FieldEditor, rowsFor } from "./FieldEditor";
import {
  liveKinds,
  localTime,
  providerName,
  starters,
  validOrigin,
} from "./schema";
import { SecretValueInput } from "./SecretRequestInput";

export type Subject =
  | { type: "item"; entry?: Item }
  | { type: "provider"; entry?: Provider; adapter?: number };

type Names = ReadonlyMap<number, string>;

const approvals = [
  { value: "ask", label: "vault.editor.approval.ask" },
  { value: "auto", label: "vault.editor.approval.auto" },
] as const;

const texts = {
  item: {
    edit: "vault.editor.editItem",
    add: "vault.addItem",
    delete: "vault.deleteItem",
    question: "vault.editor.deleteItem.question",
  },
  provider: {
    edit: "vault.editor.editProvider",
    add: "vault.addProvider",
    delete: "vault.deleteProvider",
    question: "vault.editor.deleteProvider.question",
  },
} as const;

export function providerLabel(
  provider: Pick<Provider, "kind" | "node">,
  nodes: Names,
) {
  const place =
    provider.node === null
      ? t("vault.engine")
      : (nodes.get(provider.node) ??
        t("vault.node", { id: String(provider.node) }));
  return `${providerName(provider.kind)} · ${place}`;
}

function problemOf(error: unknown): PlainKey {
  if (error instanceof VaultError) {
    if (error.status === 409 || error.status === 404)
      return "vault.editor.problem.changed";
    if (error.status === 413) return "vault.editor.problem.tooLarge";
    if (error.status === 400 || error.status === 422)
      return "vault.editor.problem.refused";
  }
  return "vault.editor.problem.connection";
}

export function VaultEditor({
  subject,
  data,
  bots,
  nodes,
  returnFocus,
  onClose,
  onLock,
  onSave,
}: {
  subject: Subject;
  data: VaultOverview;
  bots: Names;
  nodes: Names;
  returnFocus: RefObject<HTMLElement | null>;
  onClose: () => void;
  onLock: () => void;
  onSave: (change: Change, signal: AbortSignal) => Promise<void>;
}) {
  const form = useId();
  const { entry, type } = subject;
  const item = subject.type === "item" ? subject.entry : undefined;
  const connection = subject.type === "provider" ? subject.entry : undefined;
  const inUse =
    connection !== undefined &&
    data.items.some((other) => other.provider === connection.id);
  const [name, setName] = useState(entry?.name ?? "");
  const [origin, setOrigin] = useState(item?.origin ?? "");
  const [expiry, setExpiry] = useState<number | string | null>(
    item?.expires_at ?? null,
  );
  const [source, setSource] = useState(item?.provider ?? "");
  const sources = data.providers.filter(
    (other) => !liveKinds.includes(other.kind),
  );
  // A saved 1Password link takes its bots and automatic use from the
  // connection. Its references and site can't change here.
  const linked = data.providers.find(
    (other) => other.kind === "op" && other.id === item?.provider,
  );
  const provider = linked ?? sources.find((other) => other.id === source);
  const [auto, setAutomatic] = useState(
    linked !== undefined || item?.approval === "auto",
  );
  const [desktop, setDesktop] = useState(item?.desktop ?? false);
  const setAuto = (next: boolean) => {
    setAutomatic(next);
    // Desktop typing never outlives the automatic use it was allowed under.
    if (!next) setDesktop(false);
  };
  const [selected, setSelected] = useState<Access>(
    () => (connection ?? linked ?? item ?? { bots: [] }).bots,
  );
  const common = provider ? commonAccess(selected, provider.bots) : selected;
  const access = common?.filter((id) => bots.has(id)) ?? null;
  const hasAccess = access?.length !== 0;
  const automatic = auto && hasAccess;
  const typing = automatic && desktop;
  const [itemType, setItemType] = useState(0);
  const [adapter, setAdapter] = useState(
    subject.type === "provider" ? (subject.adapter ?? 0) : 0,
  );
  const schema = connection ?? data.available[adapter];
  const [replace, setReplace] = useState(entry === undefined);
  const [rows, setRows] = useState(() =>
    rowsFor(
      entry?.fields ??
        (type === "provider"
          ? (schema?.fields ?? [])
          : (starters[0]?.fields ?? [])),
    ),
  );
  const active = useRef<AbortController | null>(null);
  // Typed secrets count too, but are kept nowhere else for it.
  const choices = JSON.stringify([
    name,
    origin,
    expiry,
    source,
    auto,
    desktop,
    selected,
    itemType,
    adapter,
    replace,
    rows.map(({ field }) => field),
  ]);
  const [opened] = useState(choices);
  const dirty = choices !== opened || rows.some(({ value }) => value !== "");
  useLayoutEffect(
    () => () => {
      active.current?.abort();
    },
    [],
  );
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  /** Counts the tries, so that the same problem shows anew. */
  const [tries, setTries] = useState(0);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const title = t(texts[type][entry ? "edit" : "add"]);
  const change = async (payload: Change) => {
    if (active.current) return;
    const controller = new AbortController();
    active.current = controller;
    setBusy(true);
    setProblem(null);
    if ("values" in payload) {
      // On retry an edited value must be re-entered, not silently replaced
      // with the old one.
      setAttempt((current) => current + 1);
      setRows(
        rows.map(({ field, value, reenter }, key) => ({
          key,
          field,
          value: "",
          reenter: value !== "" || reenter === true,
        })),
      );
    }
    try {
      await onSave(payload, controller.signal);
    } catch (error) {
      if (controller.signal.aborted) return;
      active.current = null;
      setProblem(problemOf(error));
      setBusy(false);
    }
  };
  const submit = () => {
    setTries((current) => current + 1);
    const fields = rows.map(({ field }) => field);
    if (
      !name.trim() ||
      fields.some(
        (field) =>
          !field.label.trim() ||
          !/^[A-Za-z][A-Za-z0-9_-]{0,47}$/.test(field.id),
      ) ||
      new Set(fields.map((field) => field.id)).size !== fields.length
    ) {
      setProblem("vault.editor.problem.names");
      return;
    }
    const base = { id: entry?.id ?? "", name: name.trim(), fields };
    const values = changedValues(rows);
    if (type === "provider") {
      if (!schema) return;
      if (new Blob(Object.values(values)).size > 16 * 1024) {
        setProblem("vault.editor.problem.credentials");
        return;
      }
      if (schema.kind === "dcli" && replace) {
        const token = values["token"] ?? "";
        if (!/^dls_[^_]+_.+$/.test(token) || !/^[!-~]+$/.test(token)) {
          setProblem("vault.editor.problem.dashlane");
          return;
        }
      }
      void change({
        op: "save_provider",
        epoch: data.epoch,
        provider: {
          ...base,
          kind: schema.kind,
          node: schema.node,
          bots: access,
        },
        values,
      });
      return;
    }
    if (!validOrigin(origin)) {
      setProblem("vault.editor.problem.origin");
      return;
    }
    if (new Blob(Object.values(values)).size > 128 * 1024) {
      setProblem("vault.editor.problem.values");
      return;
    }
    if (
      source &&
      Object.values(values).some((value) => new Blob([value]).size > 2048)
    ) {
      setProblem("vault.editor.problem.reference");
      return;
    }
    if (
      item?.provider === null &&
      !source &&
      rows.some(
        ({ field, value, confirmed }) =>
          field.kind === "password" && value !== "" && !confirmed,
      )
    ) {
      setProblem("vault.editor.problem.passwords");
      return;
    }
    const expires =
      typeof expiry === "string"
        ? Math.floor(new Date(expiry).getTime() / 1000)
        : expiry;
    if (
      typeof expiry === "string" &&
      (!Number.isFinite(expires) || !localTime(expires).startsWith(expiry))
    ) {
      setProblem("vault.editor.problem.time");
      return;
    }
    if (!origin && hasAccess && !typing && !linked) {
      setProblem("vault.editor.problem.noWebsite");
      return;
    }
    const granted = origin !== "" || typing;
    void change({
      op: "save_item",
      epoch: data.epoch,
      item: {
        ...base,
        origin,
        provider: provider?.id ?? null,
        bots: granted ? access : [],
        approval: granted && automatic ? "auto" : "ask",
        desktop: typing,
        expires_at: expires,
      },
      values,
    });
  };
  return (
    <DetailPage
      instant
      local
      dismiss="buttons"
      dirty={!busy && dirty}
      title={title}
      description={t("vault.editor.hint")}
      action={
        <ConfirmButton size="sm" variant="ghost" onConfirm={onLock}>
          {t("vault.lockNow")}
        </ConfirmButton>
      }
      onClose={onClose}
      returnFocus={returnFocus}
      footer={
        <>
          {entry && !inUse && (
            <ConfirmDialog
              open={deleting}
              onOpenChange={(open) => {
                setDeleting(open);
                setProblem(null);
              }}
              trigger={
                <Button
                  className="
                    text-destructive
                    md:mr-auto
                  "
                  variant="ghost"
                  disabled={busy}
                >
                  {t("vault.delete")}
                </Button>
              }
              title={t(texts[type].question, { name: entry.name })}
              problem={problem && t(problem)}
              cancel={t("vault.keep")}
              confirm={t(texts[type].delete)}
              destructive
              busy={busy}
              onConfirm={() => {
                void change({ op: `delete_${type}`, id: entry.id });
              }}
            />
          )}
          <DialogCancel disabled={busy} />
          <Button type="submit" form={form} disabled={busy}>
            {entry ? t("vault.editor.save") : title}
          </Button>
        </>
      }
    >
      <form
        id={form}
        autoComplete="off"
        aria-busy={busy}
        className="flex min-w-0 flex-col gap-4 vault-fields"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy) submit();
        }}
      >
        <fieldset disabled={busy} className="flex min-w-0 flex-col gap-4">
          <TextField
            label={t("vault.editor.name")}
            problem={null}
            required
            maxLength={120}
            value={name}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
          {type === "item" && !linked && (
            <>
              {!item && (
                <Choice
                  label={t("vault.editor.type")}
                  value={itemType}
                  options={starters.map(({ name }, index) => ({
                    value: index,
                    label: t(name),
                  }))}
                  onChange={(value) => {
                    const next = starters[Number(value)];
                    if (next) {
                      setItemType(Number(value));
                      setRows(rowsFor(next.fields));
                      setAuto(false);
                    }
                  }}
                />
              )}
              {sources.length > 0 && (
                <Choice
                  label={t("vault.editor.source")}
                  value={source}
                  options={[
                    { value: "", label: t("vault.builtIn") },
                    ...sources.map((other) => ({
                      value: other.id,
                      label: `${other.name} · ${providerLabel(other, nodes)}`,
                    })),
                  ]}
                  onChange={(value) => {
                    setSource(value);
                    setRows(rowsFor(rows.map((row) => row.field)));
                    setSelected([]);
                    setAuto(false);
                  }}
                />
              )}
              <TextField
                label={t("vault.editor.origin")}
                problem={null}
                placeholder="https://example.com"
                type="url"
                autoCapitalize="none"
                spellCheck={false}
                maxLength={512}
                value={origin}
                onChange={(event) => {
                  setOrigin(event.target.value);
                  setAttempt((current) => current + 1);
                  setRows(rowsFor(rows.map((row) => row.field)));
                  setSelected([]);
                  setAuto(false);
                }}
              />
            </>
          )}
          {type === "provider" ? (
            <>
              {connection ? (
                <p className="text-sm font-medium wrap-anywhere">
                  <bdi>{providerLabel(connection, nodes)}</bdi>
                </p>
              ) : (
                <Choice
                  label={t("vault.editor.place")}
                  value={adapter}
                  options={data.available.map((other, index) => ({
                    value: index,
                    label: providerLabel(other, nodes),
                  }))}
                  onChange={(value) => {
                    const next = data.available[Number(value)];
                    if (next) {
                      setAdapter(Number(value));
                      setProblem(null);
                      setRows(rowsFor(next.fields));
                      setSelected([]);
                    }
                  }}
                />
              )}
              {inUse ? (
                <p className="text-sm text-muted-foreground">
                  {t(
                    schema?.kind === "op"
                      ? "vault.editor.inUse.live"
                      : "vault.editor.inUse.linked",
                  )}
                </p>
              ) : (
                connection &&
                rows.length > 0 && (
                  <Checkbox
                    label={t("vault.editor.replaceCredentials")}
                    checked={replace}
                    onCheckedChange={(next) => {
                      setReplace(next);
                      setRows(rowsFor(connection.fields));
                    }}
                  />
                )
              )}
              {replace && schema?.kind === "dcli" && (
                <p className="text-sm wrap-anywhere">
                  {tx("vault.editor.dashlane", {
                    command: <code>dcli devices register croffle</code>,
                    prefix: <code>dls_</code>,
                  })}
                </p>
              )}
              {replace && rows.length > 0 && <HttpNote />}
              {replace &&
                rows.map(({ field, key, value }) => (
                  <SecretValueInput
                    key={`${String(attempt)}-${String(adapter)}-${String(key)}`}
                    field={field}
                    required
                    value={value}
                    onChange={(next) => {
                      setRows((current) =>
                        current.map((row) =>
                          row.key === key ? { ...row, value: next } : row,
                        ),
                      );
                    }}
                  />
                ))}
            </>
          ) : linked ? (
            <p className="text-sm wrap-anywhere text-muted-foreground">
              {tx("vault.editor.linkedTo", {
                provider: <bdi className="text-foreground">{linked.name}</bdi>,
              })}
            </p>
          ) : (
            <FieldEditor
              key={`${String(attempt)}-${String(itemType)}-${source}`}
              rows={rows}
              onChange={setRows}
              source={{ original: item, origin, provider }}
            />
          )}
          {!linked && (
            <fieldset className="flex min-w-0 flex-col gap-1">
              <legend className="text-sm font-medium">
                {t("vault.editor.access")}
              </legend>
              {provider && provider.bots !== null && (
                <p className="text-xs text-muted-foreground">
                  {t("vault.editor.access.provider")}
                </p>
              )}
              <AccessFields
                selectLabel={t("vault.editor.access.select")}
                listLabel={t("vault.editor.access.bots")}
                access={access}
                bots={Array.from(bots, ([id, name]) => ({ id, name }))}
                labels={bots}
                disabled={busy}
                allowed={provider?.bots}
                onChange={(next) => {
                  setSelected(next);
                  setAuto(false);
                }}
              />
            </fieldset>
          )}
          {type === "item" && (origin !== "" || hasAccess) && (
            <>
              {hasAccess && !linked && (
                <Choice
                  label={t("vault.editor.approval")}
                  value={auto ? "auto" : "ask"}
                  options={approvals.map(({ value, label }) => ({
                    value,
                    label: t(label),
                  }))}
                  onChange={(value) => {
                    setAuto(value === "auto");
                  }}
                />
              )}
              {automatic && (
                <Checkbox
                  label={t("vault.editor.desktop")}
                  checked={desktop}
                  onCheckedChange={setDesktop}
                />
              )}
              {!linked && (
                <div className="flex min-w-0 flex-col gap-2">
                  <TextField
                    label={t("vault.editor.expires")}
                    type="datetime-local"
                    step="1"
                    min="1970-01-02T00:00"
                    max="9999-12-30T23:59:59"
                    problem={null}
                    value={
                      typeof expiry === "string" ? expiry : localTime(expiry)
                    }
                    onChange={(event) => {
                      setAuto(false);
                      setExpiry(event.target.value || null);
                    }}
                  />
                  {hasAccess && (
                    <div className="grid grid-cols-2 gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => {
                          setAuto(false);
                          setExpiry(Math.floor(Date.now() / 1000) + 3600);
                        }}
                      >
                        {t("vault.editor.expires.hour")}
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => {
                          setAuto(false);
                          setExpiry(new Date().setHours(24, 0, 0, 0) / 1000);
                        }}
                      >
                        {t("vault.editor.expires.midnight")}
                      </Button>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </fieldset>
        {deleting ? null : (
          <FormProblem key={tries}>{problem && t(problem)}</FormProblem>
        )}
      </form>
    </DetailPage>
  );
}

function Choice({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string | number;
  options: { value: string | number; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div
      className="
        flex min-w-0 flex-wrap items-center justify-between gap-2
        phone-stage:flex-col phone-stage:items-start phone-stage:gap-1
      "
    >
      <span className="text-sm font-medium">{label}</span>
      <SettingsSelect
        mobileField
        aria-label={label}
        options={options}
        value={value}
        onValueChange={onChange}
      />
    </div>
  );
}
