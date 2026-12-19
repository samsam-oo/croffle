import { RequestError, type AccountStatus, type Provider } from "./api";

export const PROVIDER_NAMES: Readonly<Record<Provider, string>> = {
  echo: "Echo (test)",
  codex: "Codex",
  claude: "Claude Code",
};

export const STATUS_NAMES: Readonly<Record<AccountStatus, string>> = {
  unknown: "Not checked",
  signed_in: "Signed in",
  signed_out: "Signed out",
};

/** The engine's error code of a failed request, or "unavailable". */
export function errorCode(error: unknown): string {
  return error instanceof RequestError ? error.code : "unavailable";
}
