import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import { Button, Checkbox, SettingsSelect } from "../../ui";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { Field as TextField } from "../settings/McpServerForm";
import { Problem } from "../settings/Problem";
import {
  VaultError,
  type BrowseProvider,
  type Change,
  type Item,
  type Provider,
  type VaultOverview,
} from "./api";
import { changedValues, FieldEditor, rowsFor } from "./FieldEditor";
import { OnePasswordPicker } from "./OnePassword";
import { localTime, providerName, starters, validOrigin } from "./schema";
import { SecretValueInput } from "./SecretRequestInput";

export type Subject =
  | { type: "item"; entry?: Item; browseProvider?: string }
  | { type: "provider"; entry?: Provider; adapter?: number };

type Names = ReadonlyMap<number, string>;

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
      <p className="text-xs text-muted-foreground">
        No selection means no bot access.
        {allowed && " Only bots allowed by the provider can be selected."}
      </p>
      <div
        className="
          flex bot-access-list flex-col overflow-y-auto rounded-lg bg-input p-1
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
      return "This entry changed or is still in use. Close the editor and refresh Vault.";
    if (error.status === 413)
      return "Too much data. Reduce the size of the values or file.";
    if (error.status === 400 || error.status === 422)
      return "Check the fields, access and size limits. Use only non-secret names and labels.";
  }
  return "Could not update Vault. Check your connection and try again.";
}

export function VaultEditor({
  subject,
  browse,
  data,
  bots,
  nodes,
  returnFocus,
  onClose,
  onLock,
  onSave,
}: {
  subject: Subject;
  browse: BrowseProvider;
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
  const [auto, setAuto] = useState(item?.approval === "auto");
  const initialProvider =
    subject.type === "item" ? subject.browseProvider : undefined;
  const [source, setSource] = useState(item?.provider ?? initialProvider ?? "");
  const [browsing, setBrowsing] = useState(initialProvider !== undefined);
  const provider = data.providers.find((other) => other.id === source);
  const [selected, setSelected] = useState(
    () => connection?.bots ?? item?.bots ?? [],
  );
  const access = selected.filter(
    (id) => bots.has(id) && (!provider || provider.bots.includes(id)),
  );
  const [itemType, setItemType] = useState<number | null>(0);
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
  const reader = provider && data.provider_states[provider.id];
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
      setProblem(
        "Enter a name and check that each field has a label and a unique, valid ID.",
      );
      return;
    }
    const base = { id: entry?.id ?? "", name: name.trim(), fields };
    const values = changedValues(rows);
    if (type === "provider") {
      if (!schema) return;
      if (new Blob(Object.values(values)).size > 16 * 1024) {
        setProblem("Provider credentials must total 16 KB or less.");
        return;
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
        "Enter the exact HTTPS origin, such as https://example.com, with no path or trailing slash.",
      );
      return;
    }
    if (new Blob(Object.values(values)).size > 128 * 1024) {
      setProblem("Values must total 128 KB or less, including encoded files.");
      return;
    }
    if (
      source &&
      Object.values(values).some((value) => new Blob([value]).size > 2048)
    ) {
      setProblem("Each reference must be 2 KB or less.");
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
      setProblem("Confirm each new password before replacing it in Vault.");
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
      setProblem("Choose a valid local expiry time.");
      return;
    }
    void change({
      op: "save_item",
      epoch: data.epoch,
      item: {
        ...base,
        origin,
        provider: provider?.id ?? null,
        bots: origin ? access : [],
        approval: origin && access.length && auto ? "auto" : "ask",
        expires_at: expires,
      },
      values,
    });
  };
  const cancelBrowse = () => {
    setBrowsing(false);
  };
  // Replace only the untouched default login when picking fields.
  const emptyLogin =
    !item &&
    itemType === 0 &&
    rows.length === starters[0]?.fields.length &&
    rows.every(
      (row, index) =>
        row.field === starters[0]?.fields[index] && !row.value && !row.reenter,
    );
  return (
    <ConnectionDialog
      title={browsing ? "Browse 1Password" : title}
      description="Changes apply only when submitted."
      action={
        <Button size="sm" variant="ghost" onClick={onLock}>
          Lock now
        </Button>
      }
      onClose={onClose}
      onEscape={
        browsing
          ? cancelBrowse
          : deleting
            ? () => {
                setDeleting(false);
              }
            : undefined
      }
      returnFocus={returnFocus}
    >
      {browsing && provider ? (
        <OnePasswordPicker
          provider={provider}
          browse={browse}
          rows={emptyLogin ? [] : rows}
          origin={origin}
          onCancel={cancelBrowse}
          onUse={(linked, website) => {
            setItemType(null);
            setRows(linked);
            setOrigin(website);
            setSelected([]);
            setAuto(false);
            setProblem(null);
            setBrowsing(false);
          }}
        />
      ) : (
        <form
          autoComplete="off"
          aria-busy={busy}
          className="flex min-w-0 flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (!busy && !deleting) submit();
          }}
        >
          <fieldset
            disabled={busy || deleting}
            className="flex min-w-0 flex-col gap-3"
          >
            <TextField
              label="Name"
              help="Use a descriptive name, never a secret."
              problem={null}
              required
              maxLength={120}
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
            {type === "item" && (
              <>
                {!item && itemType !== null && (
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
                {data.providers.length > 0 && (
                  <Choice
                    label="Source"
                    value={source}
                    options={[
                      { value: "", label: "Built-in Vault" },
                      ...data.providers.map((other) => ({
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
                  help="Exact HTTPS origin only. Leave blank for storage without bot access."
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
                {provider?.kind === "op" &&
                  (!reader ||
                  reader === "offline" ||
                  reader === "unavailable" ? (
                    <p className="text-sm text-muted-foreground">
                      {reader === "offline"
                        ? "Node offline."
                        : "Reader unavailable."}{" "}
                      Refresh Vault or enter references manually.
                    </p>
                  ) : (
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        setBrowsing(true);
                      }}
                    >
                      Browse 1Password
                    </Button>
                  ))}
                {item && (
                  <p className="text-xs text-muted-foreground">
                    Re-enter changed fields, or all fields if you change the
                    website or source.
                  </p>
                )}
              </>
            )}
            {type === "provider" ? (
              <>
                {connection ? (
                  <p className="text-sm font-medium">
                    {providerLabel(connection, nodes)}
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
                        setRows(rowsFor(next.fields));
                        setSelected([]);
                      }
                    }}
                  />
                )}
                <p className="text-sm text-muted-foreground">
                  Use a dedicated account with minimal access. The selected
                  engine or node receives its credentials.
                  {schema?.kind === "op" &&
                    " Save the connection before testing or browsing 1Password."}
                </p>
                {inUse ? (
                  <p className="text-sm text-muted-foreground">
                    Linked credentials cannot be replaced here. Add a new
                    provider, move linked items and re-enter their references
                    and bot permissions before deleting this connection.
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
            ) : (
              <FieldEditor
                key={`${String(attempt)}-${String(itemType)}-${source}`}
                rows={rows}
                onChange={setRows}
                source={{ original: item, origin, provider }}
              />
            )}
            {(type === "provider" || origin !== "") && (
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
            {connection &&
              access.some((id) => !connection.bots.includes(id)) && (
                <p className="text-sm text-warning">
                  Adding bots may reactivate automatic access to linked items.
                </p>
              )}
            {type === "item" && origin !== "" && (
              <>
                {access.length > 0 && (
                  <>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        size="sm"
                        variant="outline"
                        aria-pressed={!auto}
                        onClick={() => {
                          setAuto(false);
                        }}
                      >
                        Ask each time
                      </Button>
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
                    <p className="text-xs text-muted-foreground">
                      Each approval allows one submission. The time limit
                      applies to all selected bots. Expiry does not sign out an
                      existing browser session.
                    </p>
                    <Checkbox
                      label="Allow automatic submission without asking"
                      checked={auto}
                      onCheckedChange={setAuto}
                    />
                  </>
                )}
                {auto && access.length > 0 && (
                  <p className="text-sm text-warning">
                    Selected bots with Computer use on Auto can submit these
                    fields to{" "}
                    <bdi dir="ltr" className="font-mono wrap-anywhere">
                      {origin}
                    </bdi>{" "}
                    without asking.
                  </p>
                )}
                <TextField
                  label="Access expires"
                  type="datetime-local"
                  step="1"
                  min="1970-01-02T00:00"
                  max="9999-12-30T23:59:59"
                  help="Local time. Leave blank for no expiry."
                  problem={null}
                  value={
                    typeof expiry === "string" ? expiry : localTime(expiry)
                  }
                  onChange={(event) => {
                    setAuto(false);
                    setExpiry(event.target.value || null);
                  }}
                />
              </>
            )}
          </fieldset>
          <div
            className="
              sticky bottom-0 z-sticky flex flex-col gap-2 bg-surface-raised
              py-2
            "
          >
            <Problem>{problem}</Problem>
            {deleting && entry ? (
              <>
                <p role="alert" className="text-sm wrap-anywhere">
                  Delete “{entry.name}”? This cannot be undone.
                  {(type === "provider" || item?.provider) &&
                    " Nothing will be deleted at the provider."}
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
      )}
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
    <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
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
