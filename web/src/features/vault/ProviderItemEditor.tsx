import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import { t, tx, type PlainKey } from "../../i18n";
import { Button, Checkbox } from "../../ui";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { HttpNote } from "../settings/HttpNote";
import { Problem } from "../settings/Problem";
import {
  editableKinds,
  validTitle,
  validUsername,
  VaultError,
  vaultOverview,
  type CatalogEntry,
  type CatalogField,
  type Field,
  type Provider,
  type VaultOverview,
} from "./api";
import { changedValues, rowsFor } from "./FieldEditor";
import { SecretValueInput } from "./SecretRequestInput";

interface Props {
  engineKey: string;
  epoch: number;
  provider: Provider;
  vault: CatalogEntry;
  item: CatalogEntry;
  fields: CatalogField[];
  onLock: () => void;
  onSaved: (data: VaultOverview) => void;
}

function validWebsite(text: string) {
  if (
    !/^https?:\/\/[^/@]+(?:\/|$)/i.test(text) ||
    /[\s\p{Cc}?#\\]/u.test(text) ||
    new Blob([text]).size > 2048
  )
    return false;
  try {
    return ["http:", "https:"].includes(new URL(text).protocol);
  } catch {
    return false;
  }
}

function validate(
  title: string,
  website: string,
  values: Record<string, string>,
): PlainKey | null {
  if (title && !validTitle(title)) return "vault.live.edit.badTitle";
  if (website && !validWebsite(website)) return "vault.live.edit.badWebsite";
  if (Object.hasOwn(values, "username") && !validUsername(values["username"]))
    return "vault.live.edit.badUsername";
  const replacements = Object.values(values);
  if (
    replacements.length > 16 ||
    (replacements.length > 0 && new Blob(replacements).size > 64 * 1024)
  )
    return "vault.live.edit.tooMuch";
  return null;
}

function replacementRows(fields: CatalogField[]) {
  return rowsFor(
    fields.filter(
      (field) => field.editable === true && editableKinds.includes(field.kind),
    ),
  );
}

function replacementLabels(fields: Field[]) {
  // A label can recur across sections. Identify the exact replacement target.
  const labels = new Set<string>();
  const duplicates = new Set([
    t("vault.live.edit.title"),
    t("vault.live.edit.website"),
  ]);
  const shown = fields.map(({ label }) =>
    t("vault.live.edit.field", { label }),
  );
  for (const label of shown) {
    if (labels.has(label)) duplicates.add(label);
    labels.add(label);
  }
  return new Map(
    fields.map(({ id }, index) => {
      const label = shown[index] ?? "";
      return [id, duplicates.has(label) ? `${label} (${id})` : label];
    }),
  );
}

export function ProviderItemEditor(props: Props) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const { provider, vault, item, epoch, fields } = props;
  if (
    provider.kind !== "op" ||
    item.version === undefined ||
    fields.some(({ kind }) => kind === "ssh_key" || kind === "file")
  )
    return null;
  return (
    <>
      <Button
        ref={trigger}
        variant="outline"
        size="sm"
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("vault.live.edit")}
      </Button>
      {open && (
        <EditDialog
          key={`${String(epoch)}:${provider.id}:${vault.id}:${item.id}:${String(item.version)}`}
          {...props}
          version={item.version}
          returnFocus={trigger}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

function EditDialog({
  engineKey,
  epoch,
  provider,
  vault,
  item,
  fields,
  version,
  onLock,
  onSaved,
  onClose,
  returnFocus,
}: Props & {
  version: number;
  onClose: () => void;
  returnFocus: RefObject<HTMLElement | null>;
}) {
  const [title, setTitle] = useState("");
  const [website, setWebsite] = useState("");
  const [rows, setRows] = useState(() => replacementRows(fields));
  const [confirmed, setConfirmed] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(
    () => () => {
      active.current?.abort();
    },
    [],
  );
  const changed =
    title !== "" || website !== "" || rows.some((row) => row.value !== "");
  const disabled = busy || failed;
  const save = async () => {
    if (!changed || !confirmed || active.current) return;
    const values = changedValues(rows);
    const issue = validate(title, website, values);
    setConfirmed(false);
    if (issue) {
      setProblem(issue);
      return;
    }
    const controller = new AbortController();
    active.current = controller;
    setProblem(null);
    setBusy(true);
    setTitle("");
    setWebsite("");
    setRows(rows.map((row) => ({ ...row, value: "" })));
    let next: VaultOverview;
    try {
      next = await vaultOverview(
        engineKey,
        {
          op: "edit_provider_item",
          epoch,
          id: provider.id,
          edit: {
            vault: vault.id,
            item: item.id,
            version,
            no_passkey: true,
            ...(title && { title }),
            ...(website && { website }),
            values,
          },
        },
        controller.signal,
      );
    } catch (error) {
      if (controller.signal.aborted) return;
      setBusy(false);
      setFailed(true);
      setProblem(
        error instanceof VaultError && [400, 413, 415].includes(error.status)
          ? "vault.live.edit.rejected"
          : "vault.live.edit.unconfirmed",
      );
      return;
    }
    if (!controller.signal.aborted) {
      onClose();
      onSaved(next);
    }
  };
  const labels = replacementLabels(rows.map(({ field }) => field));
  return (
    <ConnectionDialog
      instant
      title={t("vault.live.edit")}
      description={t("vault.live.edit.hint")}
      action={
        <Button size="sm" variant="ghost" onClick={onLock}>
          {t("vault.lockNow")}
        </Button>
      }
      returnFocus={returnFocus}
      onClose={onClose}
      onEscape={undefined}
    >
      <div className="text-sm wrap-anywhere">
        <p className="font-medium">
          <bdi>{item.label}</bdi> · <bdi>{vault.label}</bdi>
        </p>
        {item.username && (
          <p>
            {tx("vault.username", { username: <bdi>{item.username}</bdi> })}
          </p>
        )}
      </div>
      <HttpNote />
      <fieldset
        disabled={disabled}
        aria-busy={busy}
        className="flex min-w-0 flex-col gap-3 vault-fields"
      >
        <SecretValueInput
          field={{
            id: "title",
            kind: "text",
            label: t("vault.live.edit.title"),
          }}
          value={title}
          onChange={setTitle}
          maxLength={512}
        />
        {item.website_editable && (
          <SecretValueInput
            field={{
              id: "website",
              kind: "url",
              label: t("vault.live.edit.website"),
            }}
            value={website}
            onChange={setWebsite}
            placeholder="https://example.com"
            maxLength={2048}
          />
        )}
        {website && (
          <p role="status" className="text-sm text-warning">
            {t("vault.live.edit.websiteWarning")}
          </p>
        )}
        {rows.map(({ field, value, key }) => (
          <SecretValueInput
            key={key}
            field={{ ...field, label: labels.get(field.id) ?? field.label }}
            requested={field.id !== "username" && field.kind !== "password"}
            maxLength={64 * 1024}
            value={value}
            onChange={(next) => {
              setRows((current) =>
                current.map((row) =>
                  key === row.key ? { ...row, value: next } : row,
                ),
              );
            }}
          />
        ))}
        <Checkbox
          label={t("vault.live.edit.noPasskey")}
          checked={confirmed}
          disabled={disabled}
          onCheckedChange={setConfirmed}
        />
      </fieldset>
      <Problem>{problem && t(problem)}</Problem>
      {busy && (
        <p role="status" className="text-sm text-muted-foreground">
          {t("vault.saving")}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={onClose}>
          {t("vault.cancel")}
        </Button>
        <Button
          size="sm"
          disabled={disabled || !changed || !confirmed}
          onClick={() => {
            void save();
          }}
        >
          {t("vault.live.edit.save")}
        </Button>
      </div>
    </ConnectionDialog>
  );
}
