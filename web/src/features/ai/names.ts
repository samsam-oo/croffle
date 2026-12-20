import {
  RequestError,
  type AccountProvider,
  type AccountStatus,
  type Provider,
} from "./api";

export const PROVIDER_NAMES: Readonly<Record<Provider, string>> = {
  echo: "Echo (test)",
  codex: "Codex",
  claude: "Claude Code",
};

/** What a sign-in calls the provider: the account the user signs in with. */
export const SIGN_IN_NAMES: Readonly<Record<AccountProvider, string>> = {
  claude: "Claude",
  codex: "ChatGPT",
};

/** The button that signs in a new account of the provider. */
export const SIGN_IN_ACTIONS: Readonly<Record<AccountProvider, string>> = {
  claude: "Sign in with Claude",
  codex: "Sign in with ChatGPT (Codex)",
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
