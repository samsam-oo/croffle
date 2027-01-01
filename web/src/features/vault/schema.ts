import { t, type PlainKey } from "../../i18n";
import type { Field, Item } from "./api";

export const kindTexts: Record<Field["kind"], PlainKey> = {
  text: "vault.kind.text",
  email: "vault.kind.email",
  url: "vault.kind.url",
  password: "vault.kind.password",
  concealed: "vault.kind.concealed",
  otp: "vault.kind.otp",
  api_key: "vault.kind.apiKey",
  ssh_key: "vault.kind.sshKey",
  file: "vault.kind.file",
  custom: "vault.kind.custom",
};

/**
 * The field labels are saved with the item and compared to saved ones, so
 * they are the same in every language; `fieldLabel` shows them.
 */
export const starters: { name: PlainKey; fields: Field[] }[] = [
  {
    name: "vault.type.login",
    fields: [
      { id: "username", label: "Username", kind: "text" },
      { id: "password", label: "Password", kind: "password" },
    ],
  },
  {
    name: "vault.kind.apiKey",
    fields: [{ id: "api_key", label: "API key", kind: "api_key" }],
  },
  {
    name: "vault.kind.sshKey",
    fields: [{ id: "private_key", label: "Private key", kind: "ssh_key" }],
  },
  {
    name: "vault.kind.file",
    fields: [{ id: "file", label: "File", kind: "file" }],
  },
  {
    name: "vault.type.note",
    fields: [{ id: "note", label: "Note", kind: "concealed" }],
  },
  {
    name: "vault.kind.otp",
    fields: [{ id: "otp", label: "Authenticator secret", kind: "otp" }],
  },
  {
    name: "vault.kind.custom",
    fields: [{ id: "field1", label: "", kind: "custom" }],
  },
];

/** The labels that croffle itself gives to the fields of an item. */
const labelTexts: ReadonlyMap<string, PlainKey> = new Map([
  ["Username", "vault.label.username"],
  ["Password", "vault.label.password"],
  ["API key", "vault.kind.apiKey"],
  ["Private key", "vault.label.privateKey"],
  ["File", "vault.kind.file"],
  ["Note", "vault.label.note"],
  ["Authenticator secret", "vault.label.otp"],
  ["One-time code", "vault.label.code"],
]);

/** How the label of an item's field is shown. Never save or compare it. */
export function fieldLabel({ label }: Pick<Field, "label">) {
  const text = labelTexts.get(label);
  return text ? t(text) : label;
}

/** Live catalogs are never sources for new saved links. */
export const liveKinds: readonly string[] = ["op", "dcli"];

export function providerName(kind: string) {
  switch (kind) {
    case "op":
      return "1Password";
    case "dcli":
      return "Dashlane";
    case "bw":
      return "Bitwarden";
    case "bws":
      return "Bitwarden Secrets Manager";
    case "vault":
      return "HashiCorp Vault";
    case "keychain":
      return "macOS Keychain";
    default:
      return kind;
  }
}

export function referenceHelp(kind: string) {
  switch (kind) {
    case "bw":
      return t("vault.reference.bw");
    case "bws":
      return t("vault.reference.bws");
    case "vault":
      return t("vault.reference.vault");
    case "keychain":
      return t("vault.reference.keychain");
    default:
      return t("vault.reference.other");
  }
}

/** Never strip credentials, a path, or a query to silently widen access. */
export function validOrigin(origin: string) {
  if (origin === "") return true;
  try {
    const url = new URL(origin);
    return ["http:", "https:"].includes(url.protocol) && url.origin === origin;
  } catch {
    return false;
  }
}

export function canRetain(
  item: Item | undefined,
  origin: string,
  provider: string | null,
  field: Field,
) {
  return (
    item?.origin === origin &&
    item.provider === provider &&
    item.fields.some(
      (original) =>
        original.id === field.id &&
        original.label === field.label &&
        original.kind === field.kind,
    )
  );
}

/** Local clock values for datetime-local, which does not carry a zone. */
export function localTime(seconds: number | null) {
  if (seconds === null) return "";
  const date = new Date(seconds * 1000);
  return new Date(date.getTime() - date.getTimezoneOffset() * 60_000)
    .toISOString()
    .slice(0, 19);
}
