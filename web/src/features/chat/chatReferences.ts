/**
 * Chats that a text refers to with `#`. What is sent and stored is
 * `#[42:Title]`: the ID of the chat and its title as it was chosen, which
 * alone ever shows, as `#Title` (ADR 0418). A field shows that from the start.
 * Which chat it stands for is known by having been chosen: the same words
 * typed by someone who chose none stay words.
 */

/** A span of a text, as UTF-16 offsets from its start, end exclusive. */
interface Span {
  readonly start: number;
  readonly end: number;
}

/** A chat that a text refers to. */
export interface ChatReference {
  /** Its ID, in decimal. */
  readonly id: string;
  /** Its title as it was when it was chosen. */
  readonly title: string;
}

/** Most characters, as code points, of a title in a text. */
const MAX_TITLE = 120;
const MAX_ID = 2n ** 63n - 1n;

const TOKEN =
  /#\[([1-9][0-9]{0,18}):((?:%(?:2[35]|5[BD]|40)|[^%[\]@#\p{Cc}]){1,120})\]/gu;
/** One whose end is missing, where a text was cut for a preview. */
const CUT =
  /#\[[1-9][0-9]{0,18}:((?:%(?:2[35]|5[BD]|40)|[^%[\]@#\p{Cc}])*)(?:%[245]?)?$/u;

const decode = (title: string) =>
  title.replace(/%(?:2[35]|5[BD]|40)/gu, decodeURIComponent);
const encode = (title: string) =>
  title.replace(
    /[%[\]@#]/gu,
    (sign) => `%${sign.charCodeAt(0).toString(16).toUpperCase()}`,
  );

/** The references in a text as it is stored, in order. */
export function chatReferences(
  text: string,
): readonly (Span & ChatReference)[] {
  if (!text.includes("#[")) return [];
  return Array.from(text.matchAll(TOKEN)).flatMap(
    ({ 0: written, 1: id = "", 2: label = "", index: start }) => {
      const title = decode(label);
      return title.trim() === "" || BigInt(id) > MAX_ID
        ? []
        : [{ start, end: start + written.length, id, title }];
    },
  );
}

/** What a reference to a chat titled `title` shows as. */
export function chatLabel(title: string): string {
  return `#${title}`;
}

/** `text` with each of `spans`, in order, written as `form` says. */
function rewrite<T extends Span>(
  text: string,
  spans: readonly T[],
  form: (span: T) => string,
): string {
  let next = "";
  let from = 0;
  for (const span of spans) {
    next += text.slice(from, span.start) + form(span);
    from = span.end;
  }
  return next + text.slice(from);
}

/** A stored text as people read it, each chat by its title. */
export function withChatTitles(text: string): string {
  return rewrite(text, chatReferences(text), ({ title }) => chatLabel(title));
}

/** As `withChatTitles`, for what may be only the start of a text. */
export function startWithChatTitles(text: string): string {
  return withChatTitles(text).replace(CUT, (_, label: string) =>
    chatLabel(decode(label)),
  );
}

/** A title as a reference can hold it; "" when nothing of it can be shown. */
function held(title: string): string {
  // Also half a character that a cut title may end with.
  const words = title.replace(/[\p{Cc}\p{Cs}]+/gu, " ").trim();
  return Array.from(words).slice(0, MAX_TITLE).join("").trim();
}

/** Whether a chat of that title can be named at all. */
export function isNameable(title: string): boolean {
  return held(title) !== "";
}

/** The chats chosen, by how a draft names each. */
export type ChosenForms = ReadonlyMap<string, ChatReference>;

/** Where the longest name that starts at `start` ends; `start` for none. */
function endOfForm(text: string, start: number, forms: ChosenForms): number {
  // `@#42` is a bot by its ID.
  if (text.charAt(start - 1) === "@") return start;
  let end = start;
  for (const form of forms.keys()) {
    const after = start + form.length;
    if (
      after > end &&
      text.startsWith(form, start) &&
      // Not the start of a longer word. Korean particles follow directly.
      !/^[a-z0-9]{2}$/iu.test(text.slice(after - 1, after + 1))
    ) {
      end = after;
    }
  }
  return end;
}

/**
 * The chats chosen on this page, by how a draft names each. Kept for as long
 * as the page and the account, so a draft keeps meaning the same chat wherever
 * it goes on.
 */
class ChosenChats {
  #scope = "";
  #forms: ChosenForms = new Map();
  readonly #listeners = new Set<() => void>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  /** Another map once another chat was chosen. */
  readonly forms = (): ChosenForms => this.#forms;

  /** IDs mean nothing under another account. */
  use(scope: string): void {
    if (scope === this.#scope) return;
    this.#scope = scope;
    this.#change(new Map());
  }

  /**
   * How a draft names `chat`: by its title, numbered where another chat of
   * that title was chosen before. "" for one without a title to show.
   */
  formOf({ id, title }: ChatReference): string {
    const words = held(title);
    if (words === "") return "";
    for (let count = 1; ; count += 1) {
      const form = chatLabel(
        count === 1 ? words : `${words} (${String(count)})`,
      );
      const known = this.#forms.get(form);
      if (known === undefined) {
        this.#change(new Map(this.#forms).set(form, { id, title: words }));
        return form;
      }
      if (known.id === id) return form;
    }
  }

  /** The chats a draft names, in order. */
  in(
    text: string,
    forms: ChosenForms = this.#forms,
  ): readonly (Span & ChatReference)[] {
    if (forms.size === 0) return [];
    const found: (Span & ChatReference)[] = [];
    let start = text.indexOf("#");
    while (start !== -1) {
      const end = endOfForm(text, start, forms);
      const chat = forms.get(text.slice(start, end));
      if (chat !== undefined) found.push({ ...chat, start, end });
      start = text.indexOf("#", Math.max(end, start + 1));
    }
    return found;
  }

  /** Told later: a draft that comes back is read while its field renders. */
  #change(forms: ChosenForms): void {
    this.#forms = forms;
    queueMicrotask(() => {
      for (const listener of this.#listeners) listener();
    });
  }
}

export const chosenChats = new ChosenChats();

/** A draft as it is sent: each chat chosen for it by its ID and title. */
export function withChatIds(draft: string): string {
  return rewrite(
    draft,
    chosenChats.in(draft),
    ({ id, title }) => `#[${id}:${encode(title)}]`,
  );
}

/** A draft without the chats it names, whose titles can hold anything. */
export function withoutChats(draft: string): string {
  return rewrite(draft, chosenChats.in(draft), () => "");
}

/** A text as it was sent, to go on writing it: its chats stay chosen. */
export function withChosenChats(text: string): string {
  return rewrite(text, chatReferences(text), (chat) =>
    chosenChats.formOf(chat),
  );
}
