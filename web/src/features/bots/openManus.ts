interface Prompts {
  system?: string;
  next?: string;
}

const escapes: Record<string, string> = {
  "\\": "\\",
  '"': '"',
  "'": "'",
  n: "\n",
  r: "\r",
  t: "\t",
  "\n": "",
};

/**
 * A data format, not a Python interpreter: accept only complete prompt
 * assignments, comments and whitespace. Searching for assignments by line
 * could mistake part of a docstring or expression for a standalone prompt.
 */
export function readManusPrompts(text: string): Prompts | null {
  let cursor = 0;
  function take(token: RegExp) {
    token.lastIndex = cursor;
    const match = token.exec(text);
    if (match === null) return null;
    cursor = token.lastIndex;
    return match[0];
  }

  function literal(): string | null {
    const quote = take(/"""|'''|"|'/uy);
    if (quote === null) return null;
    let start = cursor;
    let value = "";
    while (cursor < text.length) {
      if (text.startsWith(quote, cursor)) {
        value += text.slice(start, cursor);
        cursor += quote.length;
        return value;
      }
      if (quote.length === 1 && text[cursor] === "\n") return null;
      if (text[cursor] === "\\") {
        const escaped = escapes[text.charAt(cursor + 1)];
        if (escaped === undefined) return null;
        value += text.slice(start, cursor) + escaped;
        cursor += 2;
        start = cursor;
      } else {
        cursor++;
      }
    }
    return null;
  }

  const prompts: Prompts = {};
  while (cursor < text.length) {
    take(/(?:[ \t\n]|#[^\n]*)*/uy);
    if (cursor === text.length) break;
    const name = take(/SYSTEM_PROMPT|NEXT_STEP_PROMPT/uy);
    if (name === null || take(/[ \t]*=[ \t]*/uy) === null) return null;
    const key = name === "SYSTEM_PROMPT" ? "system" : "next";
    if (prompts[key] !== undefined) return null;

    const wrapped = take(/\(/uy) !== null;
    const space = wrapped ? /(?:[ \t\n]|#[^\n]*)*/uy : /[ \t]*/uy;
    let content = "";
    // Python joins adjacent string literals without adding a space.
    do {
      take(space);
      const part = literal();
      if (part === null) return null;
      content += part;
      take(space);
    } while (take(/\+/uy) !== null || /['"]/u.test(text.charAt(cursor)));
    if (wrapped && take(/\)/uy) === null) return null;
    if (take(/[ \t]*(?:#[^\n]*)?(?:\n|$)/uy) === null) return null;
    prompts[key] = content;
  }
  return prompts.system === undefined && prompts.next === undefined
    ? null
    : prompts;
}
