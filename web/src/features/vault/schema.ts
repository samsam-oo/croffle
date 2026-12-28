import type { Field, Item } from "./api";

export const kinds: Record<Field["kind"], string> = {
  text: "Text",
  email: "Email",
  url: "URL",
  password: "Password",
  concealed: "Concealed text",
  otp: "One-time password",
  api_key: "API key",
  ssh_key: "SSH key",
  file: "File",
  custom: "Custom",
};

export const starters: { name: string; fields: Field[] }[] = [
  {
    name: "Login",
    fields: [
      { id: "username", label: "Username", kind: "text" },
      { id: "password", label: "Password", kind: "password" },
    ],
  },
  {
    name: "API key",
    fields: [{ id: "api_key", label: "API key", kind: "api_key" }],
  },
  {
    name: "SSH key",
    fields: [{ id: "private_key", label: "Private key", kind: "ssh_key" }],
  },
  {
    name: "File",
    fields: [{ id: "file", label: "File", kind: "file" }],
  },
  {
    name: "Secure note",
    fields: [{ id: "note", label: "Note", kind: "concealed" }],
  },
  {
    name: "One-time password",
    fields: [{ id: "otp", label: "Authenticator secret", kind: "otp" }],
  },
  {
    name: "Custom",
    fields: [{ id: "field1", label: "", kind: "custom" }],
  },
];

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
      return "Use the item UUID followed by /username, /password or /totp.";
    case "bws":
      return "Use the secret UUID.";
    case "vault":
      return "Use mount/path#field for a KV v2 secret.";
    case "keychain":
      return "Use a service/account allowed by the node operator.";
    default:
      return "Use the reference format specified by the provider operator.";
  }
}

/** Never strip credentials, a path, or a query to silently widen access. */
export function validOrigin(origin: string) {
  if (origin === "") return true;
  try {
    const url = new URL(origin);
    return url.protocol === "https:" && url.origin === origin;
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
