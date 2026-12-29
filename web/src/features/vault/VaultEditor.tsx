import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import { Button, Checkbox, SettingsSelect } from "../../ui";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { HttpNote } from "../settings/HttpNote";
import { Field as TextField } from "../settings/McpServerForm";
import { Problem } from "../settings/Problem";
import {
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

const approvalOptions = [
  { value: "ask", label: "Ask each time" },
  { value: "auto", label: "Allow automatic use" },
];

export function providerLabel(
  provider: Pick<Provider, "kind" | "node">,
  nodes: Names,
) {
  const place =
    provider.node === null
      ? "Engine"
      : (nodes.get(provider.node) ?? `Node ${String(provider.node)}`);
  return `${providerName(provider.kind)} · ${place}`;
}

function BotAccess({
  bots,
  selected,
  allowed,
  onChange,
}: {
  bots: Names;
  selected: number[];
  allowed: number[] | undefined;
  onChange: (ids: number[]) => void;
}) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-1">
      <legend className="text-sm font-medium">Bot access</legend>
      {allowed && bots.size > 0 && (
        <p className="text-xs text-muted-foreground">
          Bots need provider access first.
        </p>
      )}
      <div
        className="
          flex flex-col rounded-lg bg-input p-1
          desktop-stage:bot-access-list desktop-stage:overflow-y-auto
        "
      >
        {bots.size === 0 && (
          <p className="p-2 text-sm text-muted-foreground">No bots yet.</p>
        )}
        {Array.from(bots, ([id, label]) => {
          const checked = selected.includes(id);
          return (
            <Checkbox
              key={id}
              className="px-2"
              label={label}
              checked={checked}
              disabled={
                (!checked && selected.length >= 128) ||
                (allowed !== undefined && !allowed.includes(id))
              }
              onCheckedChange={(next) => {
                onChange(
                  next
                    ? [...selected, id]
                    : selected.filter((other) => other !== id),
                );
              }}
            />
          );
        })}
      </div>
    </fieldset>
  );
}

function message(error: unknown) {
  if (error instanceof VaultError) {
    if (error.status === 409 || error.status === 404)
      return "Entry changed or in use. Close the editor and refresh Vault.";
    if (error.status === 413) return "Use smaller values or a smaller file.";
    if (error.status === 400 || error.status === 422)
      return "Check fields, bot access and size limits.";
  }
  return "Check your connection and try again.";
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
  const [selected, setSelected] = useState(
    connection?.bots ?? linked?.bots ?? item?.bots ?? [],
  );
  const access = selected.filter(
    (id) => bots.has(id) && (!provider || provider.bots.includes(id)),
  );
  const automatic = auto && access.length > 0;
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
  useLayoutEffect(
    () => () => {
      active.current?.abort();
    },
    [],
  );
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const title = `${entry ? "Edit" : "Add"} ${type}`;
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
      setProblem(message(error));
      setBusy(false);
    }
  };
  const submit = () => {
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
      setProblem("Check the name, field labels and unique field IDs.");
      return;
    }
    const base = { id: entry?.id ?? "", name: name.trim(), fields };
    const values = changedValues(rows);
    if (type === "provider") {
      if (!schema) return;
      if (new Blob(Object.values(values)).size > 16 * 1024) {
        setProblem("Limit credentials to 16 KB total.");
        return;
      }
      if (schema.kind === "dcli" && replace) {
        const token = values["token"] ?? "";
        if (!/^dls_[^_]+_.+$/.test(token) || !/^[!-~]+$/.test(token)) {
          setProblem("Paste only the dls_ value from dcli devices register.");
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
      setProblem(
        "Use the exact HTTPS origin without a path or trailing slash.",
      );
      return;
    }
    if (new Blob(Object.values(values)).size > 128 * 1024) {
      setProblem("Limit values to 128 KB total, including encoded files.");
      return;
    }
    if (
      source &&
      Object.values(values).some((value) => new Blob([value]).size > 2048)
    ) {
      setProblem("Limit each reference to 2 KB.");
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
      setProblem("Confirm each new password.");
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
      setProblem("Choose a valid local time.");
      return;
    }
    if (!origin && access.length > 0 && !typing && !linked) {
      setProblem(
        "Without a website, choose Allow automatic use and Allow desktop typing, or remove bot access.",
      );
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
    <ConnectionDialog
      instant
      title={title}
      description="Changes apply when saved."
      action={
        <Button size="sm" variant="ghost" onClick={onLock}>
          Lock now
        </Button>
      }
      onClose={onClose}
      onEscape={
        deleting
          ? () => {
              setDeleting(false);
            }
          : undefined
      }
      returnFocus={returnFocus}
    >
      <form
        autoComplete="off"
        aria-busy={busy}
        className="flex min-w-0 flex-col gap-3 vault-fields"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy && !deleting) submit();
        }}
      >
        <fieldset
          disabled={busy || deleting}
          className="
            flex min-w-0 flex-col gap-3
            phone-stage:**:scroll-mb-16
          "
        >
          <TextField
            label="Name"
            help="Keep secrets out of names."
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
                  label="Item type"
                  value={itemType}
                  options={starters.map(({ name }, index) => ({
                    value: index,
                    label: name,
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
                  label="Source"
                  value={source}
                  options={[
                    { value: "", label: "Built-in Vault" },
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
                label="Website origin"
                help={
                  item
                    ? "Without a website, bots can only use desktop typing. Re-enter all fields if you change the site or source."
                    : "Without a website, bots can only use desktop typing."
                }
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
                  label="Provider and location"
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
                  {schema?.kind === "op"
                    ? "Delete existing Vault links before replacing credentials."
                    : "To replace credentials, move linked items to a new provider. Re-enter references and review bot access."}
                </p>
              ) : (
                connection &&
                rows.length > 0 && (
                  <Checkbox
                    label="Replace all credentials"
                    checked={replace}
                    onCheckedChange={(next) => {
                      setReplace(next);
                      setRows(rowsFor(connection.fields));
                    }}
                  />
                )
              )}
              {replace && rows.length > 0 && (
                <p className="text-xs text-muted-foreground">
                  The selected engine or node receives these credentials.{" "}
                  {schema?.kind === "dcli"
                    ? "Use a dedicated Dashlane account with only the logins you need. The keys contain the encoded master password."
                    : schema?.kind === "op"
                      ? "Limit which vaults this account can access."
                      : "Use a restricted account."}
                </p>
              )}
              {replace && schema?.kind === "dcli" && (
                <p className="text-sm wrap-anywhere">
                  Run <code>dcli devices register croffle</code>. Paste only the{" "}
                  <code>dls_</code> value, not your master password.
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
              Linked to <bdi className="text-foreground">{linked.name}</bdi>.{" "}
              {access.length > 0
                ? "Bot access and automatic use come from this connection."
                : "No bots have access to this connection."}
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
            <BotAccess
              bots={bots}
              selected={access}
              allowed={provider?.bots}
              onChange={(next) => {
                setSelected(next);
                setAuto(false);
              }}
            />
          )}
          {type === "provider" &&
          schema &&
          liveKinds.includes(schema.kind) &&
          access.length > 0 ? (
            <p className="text-sm text-warning">
              {schema.kind === "dcli"
                ? "Selected bots can see all Dashlane login names and field labels without asking."
                : "Selected bots can see names and field labels across all accessible 1Password vaults without asking."}{" "}
              With Computer use on Auto, they can fill or submit a login without
              asking in private direct chats if it’s the only match for the
              exact HTTPS site. If several accounts match, you choose.
              {schema.kind === "op" &&
                inUse &&
                " Auto also lets them use linked items on saved sites without approval."}
              {data.items.some(
                (other) => other.provider === connection?.id && other.desktop,
              ) &&
                " They can type linked items that allow desktop typing into any app on computers they can use."}{" "}
              Site scripts can read values filled on the page.
            </p>
          ) : (
            connection &&
            inUse &&
            access.some((id) => !connection.bots.includes(id)) && (
              <p className="text-sm text-warning">
                Adding bots may restore automatic fill or submission for linked
                items. Site scripts can read values filled on the page.
              </p>
            )
          )}
          {type === "item" && (origin !== "" || access.length > 0) && (
            <>
              {access.length > 0 && !linked && (
                <div className="flex min-w-0 flex-col gap-1">
                  <Choice
                    label="Approval"
                    value={auto ? "auto" : "ask"}
                    options={approvalOptions}
                    onChange={(value) => {
                      setAuto(value === "auto");
                    }}
                  />
                  {auto && origin !== "" && (
                    <p className="text-sm text-warning">
                      With Computer use on Auto, selected bots can fill or
                      submit this item at{" "}
                      <bdi dir="ltr" className="font-mono wrap-anywhere">
                        {origin}
                      </bdi>{" "}
                      without asking. Site scripts can read values filled on the
                      page.
                    </p>
                  )}
                </div>
              )}
              {automatic && (
                <div className="flex min-w-0 flex-col gap-1">
                  <Checkbox
                    label="Allow desktop typing"
                    checked={desktop}
                    onCheckedChange={setDesktop}
                  />
                  {desktop && (
                    <p className="text-sm text-warning">
                      Bots with access can type these values into any app on
                      computers they can use, without asking. A bot can see a
                      value typed into a visible field.
                    </p>
                  )}
                </div>
              )}
              {!linked && (
                <div className="flex min-w-0 flex-col gap-2">
                  <TextField
                    label="Access expires"
                    type="datetime-local"
                    step="1"
                    min="1970-01-02T00:00"
                    max="9999-12-30T23:59:59"
                    help={
                      expiry === null
                        ? "Local time. Blank means no expiry."
                        : "Local time for all selected bots. Expiry doesn’t sign them out."
                    }
                    problem={null}
                    value={
                      typeof expiry === "string" ? expiry : localTime(expiry)
                    }
                    onChange={(event) => {
                      setAuto(false);
                      setExpiry(event.target.value || null);
                    }}
                  />
                  {access.length > 0 && (
                    <div className="grid grid-cols-2 gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => {
                          setAuto(false);
                          setExpiry(Math.floor(Date.now() / 1000) + 3600);
                        }}
                      >
                        One hour
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => {
                          setAuto(false);
                          setExpiry(new Date().setHours(24, 0, 0, 0) / 1000);
                        }}
                      >
                        Until midnight
                      </Button>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </fieldset>
        {/* The sheet scroller reserves its bottom inset below sticky content. */}
        <div
          className="
            sticky bottom-0 z-sticky flex flex-col gap-2 bg-surface-raised py-2
            phone-stage:sheet-footer-inset
          "
        >
          <Problem>{problem}</Problem>
          {deleting && entry ? (
            <>
              <p role="alert" className="text-sm wrap-anywhere">
                Permanently delete “{entry.name}” from Vault?
                {(type === "provider" || item?.provider) &&
                  " Provider data stays intact."}
              </p>
              <div className="flex justify-end gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  onClick={() => {
                    setDeleting(false);
                    setProblem(null);
                  }}
                >
                  Keep
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={busy}
                  onClick={() => {
                    void change({ op: `delete_${type}`, id: entry.id });
                  }}
                >
                  Delete {type}
                </Button>
              </div>
            </>
          ) : (
            <div className="flex flex-wrap items-center justify-end gap-2">
              {entry && !inUse && (
                <Button
                  size="sm"
                  className="mr-auto text-destructive"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => {
                    setDeleting(true);
                    setProblem(null);
                  }}
                >
                  Delete
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={onClose}
              >
                Cancel
              </Button>
              <Button size="sm" type="submit" disabled={busy}>
                {entry ? "Save changes" : title}
              </Button>
            </div>
          )}
        </div>
      </form>
    </ConnectionDialog>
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
