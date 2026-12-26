import { onTestFinished, vi } from "vitest";

/** The page's jsdom instance, which Vitest's jsdom environment provides. */
declare const jsdom: {
  reconfigure(settings: { readonly url: string }): void;
};

/**
 * Moves the whole page to the start page of `origin`, so that its address,
 * its history, and its links agree, until the test has finished.
 */
function moveTo(origin: string) {
  const before = window.location.origin;
  onTestFinished(() => {
    jsdom.reconfigure({ url: before });
  });
  jsdom.reconfigure({ url: origin });
}

/**
 * The browser as it is with croffle open on another host over plain HTTP: an
 * insecure context, with only the parts of Web Crypto such a page gets.
 * Undone after each test, like every stubbed global.
 */
export function openOverHttp(origin = "http://engine.example.com:8080") {
  moveTo(origin);
  vi.stubGlobal("isSecureContext", false);
  vi.stubGlobal("crypto", {
    getRandomValues: crypto.getRandomValues.bind(crypto),
  });
}

/** Origins browsers treat as secure contexts, with and without TLS. */
export const SECURE_ORIGINS = [
  "https://engine.example.com",
  "http://localhost:8080",
] as const;

/** The browser with croffle open on one of the `SECURE_ORIGINS`. */
export function openSecurely(origin: (typeof SECURE_ORIGINS)[number]) {
  moveTo(origin);
  vi.stubGlobal("isSecureContext", true);
}
