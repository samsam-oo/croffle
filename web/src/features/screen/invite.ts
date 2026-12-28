/**
 * One-time node links and the install and pair lines shown for them. The
 * lines never contain the link, its token, or the origin: the node reads the
 * link on stdin, from the clipboard when the line runs or at its own prompt,
 * so it stays out of shell history and the process list.
 */
import {
  RequestError,
  invalid,
  record,
  request,
  text,
} from "../connection/http";

/** How long the engine accepts a node link after issuing it. */
export const INVITE_LIFETIME_MS = 5 * 60 * 1000;

export type Os = "linux" | "macos" | "windows";

/** Where `croffle pair` gets the link from. */
export type Method = "clipboard" | "prompt";

export const OPERATING_SYSTEMS: readonly { value: Os; label: string }[] = [
  { value: "linux", label: "Linux" },
  { value: "macos", label: "macOS" },
  { value: "windows", label: "Windows" },
];

/** Builds the croffle CLI from a checkout; no published binaries exist. */
const INSTALL = "cargo install --locked --path node";
/**
 * macOS builds target macOS 14, the oldest system with every
 * ScreenCaptureKit call the node's built-in screen uses, so the Swift
 * libraries it links load at run time.
 */
const MACOS_INSTALL = `MACOSX_DEPLOYMENT_TARGET=14.0 ${INSTALL}`;

/** Pairs, then installs and starts the node as a background service. */
export const PAIR_COMMAND = "croffle pair";

/**
 * AI screen control on a Mac is opt-in, so the plain macOS lines empty
 * `CROFFLE_CUA_DRIVER`: a value left in the shell cannot turn it on. Pairing
 * saves the shell's settings for the background service, so it matters there
 * as much as for a run in the terminal.
 */
const MACOS_AI_OFF = "CROFFLE_CUA_DRIVER= ";

const PROMPT_PAIR: Readonly<Record<Os, string>> = {
  linux: PAIR_COMMAND,
  macos: `${MACOS_AI_OFF}${PAIR_COMMAND}`,
  windows: PAIR_COMMAND,
};

const CLIPBOARD_PAIR: Readonly<Record<Os, string>> = {
  linux: `{ wl-paste --no-newline 2>/dev/null || xclip -selection clipboard -o 2>/dev/null || xsel --clipboard --output; } | ${PROMPT_PAIR.linux}`,
  macos: `pbpaste | ${PROMPT_PAIR.macos}`,
  windows: `Get-Clipboard | ${PROMPT_PAIR.windows}`,
};

/** Pairs without a background service, to run the node in the terminal. */
export const TERMINAL_PAIR = `${PAIR_COMMAND} --no-daemon`;

/** Runs a paired node in the terminal until it is stopped there. */
export const TERMINAL_RUN: Readonly<Record<Os, string>> = {
  linux: "croffle run",
  macos: `${MACOS_AI_OFF}croffle run`,
  windows: "croffle run",
};

/**
 * AI screen control on a Mac runs from the expanded croffle bundle, a folder
 * with the croffle CLI next to the signed CuaDriver.app. These lines run
 * in that folder; `./` keeps a different croffle on `PATH` out of it.
 */
export const MACOS_BUNDLE_PAIR: Readonly<Record<Method, string>> = {
  clipboard: `pbpaste | ./${PAIR_COMMAND} --computer-use`,
  prompt: `./${PAIR_COMMAND} --computer-use`,
};

/** Moves an already paired Mac's background service to the bundle. */
export const MACOS_BUNDLE_SERVICE = "./croffle daemon install --computer-use";

/** The pairing step alone, for a node that is already installed. */
export function pairCommand(os: Os, method: Method): string {
  return (method === "clipboard" ? CLIPBOARD_PAIR : PROMPT_PAIR)[os];
}

/**
 * Install, then pair only if the install succeeded. Windows PowerShell 5.1
 * has no `&&`, so the Windows line checks `$?` instead.
 */
export function installAndPairCommand(os: Os, method: Method): string {
  const pair = pairCommand(os, method);
  switch (os) {
    case "windows":
      return `${INSTALL}; if ($?) { ${pair} }`;
    case "macos":
      return `${MACOS_INSTALL} && ${pair}`;
    case "linux":
      return `${INSTALL} && ${pair}`;
  }
}

/** Best guess of the visitor's system; the dialog lets them change it. */
export function guessOs(userAgent: string): Os {
  if (/Windows/i.test(userAgent)) {
    return "windows";
  }
  return /Mac OS|Macintosh/i.test(userAgent) ? "macos" : "linux";
}

/**
 * Whether the app is open at a loopback address, so a link built from this
 * origin only reaches an engine on the same computer.
 */
export function isLoopback(hostname: string): boolean {
  return (
    hostname === "localhost" ||
    hostname.endsWith(".localhost") ||
    hostname === "[::1]" ||
    /^127(?:\.\d{1,3}){3}$/.test(hostname)
  );
}

export function inviteLink(origin: string, token: string): string {
  return `${origin}/#pair=${token}`;
}

/**
 * `POST /api/nodes/pair`: the active device asks for a one-time node token.
 * A reply that is not 64 lowercase hex digits breaks the contract.
 */
export async function issueInvite(key: string): Promise<string> {
  const token = text(
    record(await request("POST", "/api/nodes/pair", key, {}))["token"],
  );
  if (!/^[0-9a-f]{64}$/.test(token)) {
    throw invalid();
  }
  return token;
}

/** A short reason for a refused or failed link request. */
export function inviteError(error: unknown): string {
  if (error instanceof RequestError) {
    if (error.status === 401 || error.status === 403) {
      return "This device may not add nodes. Pair it again and retry.";
    }
    if (error.status === 429) {
      return "Too many links were requested. Wait a minute and try again.";
    }
  }
  return "Could not create a link. Check the connection and try again.";
}
