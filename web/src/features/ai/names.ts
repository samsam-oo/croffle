import { t, type PlainKey } from "../../i18n";
import {
  RequestError,
  type AccountProvider,
  type AccountStatus,
  type Provider,
} from "./api";

export const PROVIDER_NAMES: Readonly<Record<Provider, string>> = {
  codex: "Codex",
  claude: "Claude Code",
};

/** What a sign-in calls the provider: the account the user signs in with. */
export const SIGN_IN_NAMES: Readonly<Record<AccountProvider, string>> = {
  claude: "Claude",
  codex: "ChatGPT",
};

const SIGN_IN_ACTIONS: Readonly<Record<AccountProvider, PlainKey>> = {
  claude: "ai.signIn.claude",
  codex: "ai.signIn.codex",
};

/** The button that signs in a new account of the provider. */
export function signInAction(provider: AccountProvider): string {
  return t(SIGN_IN_ACTIONS[provider]);
}

const STATUS_NAMES: Readonly<Record<AccountStatus, PlainKey>> = {
  unknown: "ai.status.unknown",
  signed_in: "ai.status.signedIn",
  signed_out: "ai.status.signedOut",
};

export function statusName(status: AccountStatus): string {
  return t(STATUS_NAMES[status]);
}

/** The engine's error code of a failed request, or "unavailable". */
export function errorCode(error: unknown): string {
  return error instanceof RequestError ? error.code : "unavailable";
}
