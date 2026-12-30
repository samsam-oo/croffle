/**
 * How the steps of `/images` ended, in words. The engine logs codes and
 * account IDs alone, as JSON: `{"account":3,"passed":[…]}` for a picture that
 * was made, `{"why":"limited",…}` for one that was not. That JSON is never
 * shown; one that does not read as such is a plain failure.
 */
import { listFormat, t, type PlainKey } from "../../i18n";

/** The step that makes a picture. */
export const DRAW = "/images generate";

const IMAGES = /^\/images (?:send|generate)(?=\s|$)/u;
/** Pictures an approval lists that nobody is contacted for. */
const NEAR: ReadonlySet<string> = new Set([
  "inline",
  "screenshot",
  "picture in this chat",
]);

/** Whether an action, or the text that asks to approve it, is of `/images`. */
export function ofImages(action: string): boolean {
  return IMAGES.test(action);
}

/** A picture of an approval that is a file on a node: its ID, then the path. */
const ON_NODE = /^node ([1-9][0-9]*): /u;
const names = listFormat();

/**
 * Where the pictures come from that `text` asks to get, and what for; null
 * when it is no approval of `/images`. The files themselves are in the text.
 */
export function pictureSources(
  text: string,
  nodeName: (id: number) => string | undefined,
): { readonly label: string; readonly where: string } | null {
  if (!ofImages(text)) {
    return null;
  }
  const { images } = parse(text.slice(text.indexOf("{"))) ?? {};
  const nodes = new Set<string>();
  let web = false;
  for (const image of Array.isArray(images) ? images : []) {
    const [, node] = ON_NODE.exec(String(image)) ?? [];
    if (node !== undefined) {
      nodes.add(nodeName(Number(node)) ?? t("chat.picture.get.unknownNode"));
    } else if (!NEAR.has(String(image))) {
      web = true;
    }
  }
  const from = names([...nodes]);
  return {
    label:
      nodes.size === 0
        ? t("chat.picture.get.web")
        : web
          ? t("chat.picture.get.both", { nodes: from })
          : t("chat.picture.get.node", { nodes: from }),
    where: t(
      text.startsWith(DRAW) ? "chat.picture.get.make" : "chat.picture.get.send",
    ),
  };
}

/** An account that made no picture, by its ID, and the code of why. */
interface Tried {
  readonly account: number;
  readonly why: string;
}

/** How a step of `/images` ended. */
export interface PictureEnd {
  /** The code of why it failed; null for one that did not. */
  readonly why: string | null;
  /** The account that made the picture. */
  readonly account: number | null;
  /** The engine made it smaller to fit a chat. */
  readonly reduced: boolean;
  /** The accounts that made none, in the order they were tried. */
  readonly tried: readonly Tried[];
}

/** Why there is no picture, as a sentence. */
const REASONS: ReadonlyMap<string, PlainKey> = new Map([
  ["off", "chat.picture.why.off"],
  ["no_account", "chat.picture.why.noAccount"],
  ["none_chosen", "chat.picture.why.noneChosen"],
  ["signed_out", "chat.picture.why.signedOut"],
  ["limited", "chat.picture.why.limited"],
  ["unsupported", "chat.picture.why.unsupported"],
  ["refused", "chat.picture.why.refused"],
  ["timed_out", "chat.picture.why.timedOut"],
  ["too_large", "chat.picture.why.tooLarge"],
  ["unfinished", "chat.picture.why.unfinished"],
  // Files that are to be shown, or to start from.
  ["format", "chat.picture.why.format"],
  ["broken", "chat.picture.why.broken"],
  ["no_file", "chat.picture.why.noFile"],
  ["node_offline", "chat.picture.why.nodeOffline"],
  // The engine's plain faults; its `limited` is not that of an account.
  ["fault:limited", "chat.picture.why.overLimit"],
  ["fault:invalid", "chat.picture.why.invalid"],
  ["fault:forbidden", "chat.picture.why.forbidden"],
  ["fault:conflict", "chat.picture.why.conflict"],
  ["fault:unavailable", "chat.picture.why.unavailable"],
]);

/** The same of one account among several, in a few words. */
const TRIED: ReadonlyMap<string, PlainKey> = new Map([
  ["signed_out", "chat.picture.tried.signedOut"],
  ["limited", "chat.picture.tried.limited"],
  ["unsupported", "chat.picture.tried.unsupported"],
  ["refused", "chat.picture.tried.refused"],
  ["timed_out", "chat.picture.tried.timedOut"],
  ["too_large", "chat.picture.tried.tooLarge"],
]);

type Fields = Readonly<Record<string, unknown>>;

function fieldsOf(value: unknown): Fields | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Fields)
    : null;
}

function parse(text: string): Fields | null {
  try {
    return fieldsOf(JSON.parse(text));
  } catch {
    return null;
  }
}

function idOf(value: unknown): number | null {
  return Number.isSafeInteger(value) && Number(value) > 0
    ? Number(value)
    : null;
}

/** Reads the outcome of a step of `/images`. */
export function pictureEnd({
  kind,
  text,
}: {
  readonly kind: "result" | "error";
  readonly text: string;
}): PictureEnd {
  const fields = parse(text) ?? {};
  const last = idOf(fields["account"]);
  const passed = Array.isArray(fields["passed"]) ? fields["passed"] : [];
  const tried = passed.flatMap((entry: unknown): Tried[] => {
    const { account, why } = fieldsOf(entry) ?? {};
    const id = idOf(account);
    return id === null
      ? []
      : [{ account: id, why: typeof why === "string" ? why : "" }];
  });
  if (kind === "result") {
    return {
      why: null,
      account: last,
      reduced: fields["reduced"] === true,
      tried,
    };
  }
  const code = fields["why"];
  const why = typeof code === "string" ? code : `fault:${text}`;
  return {
    why,
    account: null,
    reduced: false,
    tried: last === null ? tried : [...tried, { account: last, why }],
  };
}

/** Why a step of `/images` failed, as a sentence. */
export function pictureReason(why: string): string {
  return t(REASONS.get(why) ?? "chat.picture.why.failed");
}

/** The account's label where the app knows it, else its number. */
export function pictureAccount(
  account: number,
  accounts: ReadonlyMap<number, string>,
): string {
  return (
    accounts.get(account) ?? t("chat.picture.account", { id: String(account) })
  );
}

/** Which accounts made no picture and why, on one line; null for none. */
export function triedAccounts(
  { tried }: PictureEnd,
  accounts: ReadonlyMap<number, string>,
): string | null {
  return tried.length === 0
    ? null
    : tried
        .map(({ account, why }) =>
          t("chat.picture.tried", {
            account: pictureAccount(account, accounts),
            why: t(TRIED.get(why) ?? "chat.picture.tried.failed"),
          }),
        )
        .join(", ");
}
