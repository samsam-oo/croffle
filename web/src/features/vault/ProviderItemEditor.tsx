import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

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
    !/^https:\/\/[^/@]+(?:\/|$)/i.test(text) ||
    /[\s\p{Cc}?#\\]/u.test(text) ||
    new Blob([text]).size > 2048
  )
    return false;
  try {
    return new URL(text).protocol === "https:";
  } catch {
    return false;
  }
}

function validate(
  title: string,
  website: string,
  values: Record<string, string>,
) {
  if (title && !validTitle(title))
    return "Use a nonblank title up to 512 bytes without control characters.";
  if (website && !validWebsite(website))
    return "Use an HTTPS website up to 2 KB without credentials, a query or a fragment.";
  if (Object.hasOwn(values, "username") && !validUsername(values["username"]))
    return "Use a nonblank username up to 512 bytes, not a URL or token.";
  const replacements = Object.values(values);
  if (
    replacements.length > 16 ||
    (replacements.length > 0 && new Blob(replacements).size > 64 * 1024)
  )
    return "Replace up to 16 fields at a time, up to 64 KB total.";
  return null;
}

function replacementRows(fields: CatalogField[]) {
  const editable = fields.filter(
    (field) => field.editable === true && editableKinds.includes(field.kind),
  );
  // A label can recur across sections. Identify the exact replacement target.
  const labels = new Set<string>();
  const duplicates = new Set(["title", "primary website"]);
  for (const { label } of editable) {
    if (labels.has(label)) duplicates.add(label);
    labels.add(label);
  }
  return rowsFor(
    editable.map(({ id, kind, label }) => ({
      id,
      kind,
      label: duplicates.has(label) ? `New ${label} (${id})` : `New ${label}`,
    })),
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
        Edit item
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
  const warning = useId();
  const [title, setTitle] = useState("");
  const [website, setWebsite] = useState("");
  const [rows, setRows] = useState(() => replacementRows(fields));
  const [confirmed, setConfirmed] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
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
          ? "Edit rejected. Close this editor and refresh before making changes."
          : "Save not confirmed. Check the item in 1Password, then close this editor and refresh.",
      );
      return;
    }
    if (!controller.signal.aborted) {
      onClose();
      onSaved(next);
    }
  };
  return (
    <ConnectionDialog
      instant
      title="Edit item"
      description="Changes apply to the original item in 1Password."
      action={
        <Button size="sm" variant="ghost" onClick={onLock}>
          Lock now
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
            Username: <bdi>{item.username}</bdi>
          </p>
        )}
      </div>
      <p className="text-sm text-muted-foreground">
        This changes the original item in 1Password, not your account on the
        website. Leave fields blank to keep their values. Bots with access can
        see the title and login username.
      </p>
      <HttpNote />
      <fieldset
        disabled={disabled}
        aria-busy={busy}
        className="flex min-w-0 flex-col gap-3 vault-fields"
      >
        <SecretValueInput
          field={{ id: "title", kind: "text", label: "New title" }}
          value={title}
          onChange={setTitle}
          maxLength={512}
        />
        {item.website_editable && (
          <SecretValueInput
            field={{ id: "website", kind: "url", label: "New primary website" }}
            value={website}
            onChange={setWebsite}
            placeholder="https://example.com"
            maxLength={2048}
          />
        )}
        {website && (
          <p role="status" className="text-sm text-warning">
            Bots with access to this connection may be able to sign in
            automatically on the new HTTPS origin.
          </p>
        )}
        {rows.map(({ field, value, key }) => (
          <SecretValueInput
            key={key}
            field={field}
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
        <p id={warning} className="text-sm text-warning">
          Editing 1Password JSON can erase a passkey even when the CLI cannot
          detect it. Check the item in 1Password before saving.
        </p>
        <Checkbox
          aria-describedby={warning}
          label="I verified this item has no passkey"
          checked={confirmed}
          disabled={disabled}
          onCheckedChange={setConfirmed}
        />
      </fieldset>
      <Problem>{problem}</Problem>
      {busy && (
        <p role="status" className="text-sm text-muted-foreground">
          Saving… Closing now may not cancel the change.
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={onClose}>
          Cancel
        </Button>
        <Button
          size="sm"
          disabled={disabled || !changed || !confirmed}
          onClick={() => {
            void save();
          }}
        >
          Save to 1Password
        </Button>
      </div>
    </ConnectionDialog>
  );
}
