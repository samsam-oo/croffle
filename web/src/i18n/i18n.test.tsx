import { act, render, screen } from "@testing-library/react";
import { memo, useMemo } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { en } from "./en";
import {
  dateFormat,
  listFormat,
  locale,
  prepareLocale,
  relativeTimeFormat,
  setLocale,
  t,
  tx,
  useLocale,
  useT,
} from "../i18n";
import { Input } from "../ui";
import { ko } from "./ko";
import type { Message } from "./messages";

function browser(...languages: string[]) {
  vi.spyOn(navigator, "language", "get").mockReturnValue(languages[0] ?? "");
  vi.spyOn(navigator, "languages", "get").mockReturnValue(languages);
}

afterEach(async () => {
  vi.restoreAllMocks();
  await act(() => setLocale("en"));
  localStorage.clear();
});

describe("the texts", () => {
  const english: Readonly<Record<string, Message>> = en;
  const korean: Readonly<Record<string, Message>> = ko;

  it("have the same keys in both languages", () => {
    expect(Object.keys(korean).sort()).toEqual(Object.keys(english).sort());
  });

  it("take the same parameters in both languages", () => {
    const names = (message: Message) => {
      const texts =
        typeof message === "string" ? [message] : Object.values(message);
      const found = texts.flatMap((text) =>
        [...text.matchAll(/\{([^}]*)\}/gu)].map(([, name]) => name),
      );
      return [...new Set(found)].sort();
    };
    const all = (texts: Readonly<Record<string, Message>>) =>
      Object.fromEntries(
        Object.entries(texts).map(([key, text]) => [key, names(text)]),
      );
    expect(all(korean)).toEqual(all(english));
  });
});

describe("t", () => {
  it("picks the plural form and writes numbers as in the language", async () => {
    expect(t("settings.search.count", { count: 1 })).toBe("1 result");
    expect(t("settings.search.count", { count: 1234 })).toBe("1,234 results");
    await setLocale("ko");
    expect(t("settings.search.count", { count: 1 })).toBe("결과 1개");
  });

  it("keeps a value that looks like a parameter as it is", () => {
    expect(t("settings.titleOf", { page: "{page} $&" })).toBe(
      "{page} $& — Settings",
    );
  });

  it("puts elements into a sentence", () => {
    render(<p>{tx("settings.titleOf", { page: <b>Theme</b> })}</p>);
    expect(screen.getByText("Theme").parentElement).toHaveTextContent(
      "Theme — Settings",
    );
  });

  it("checks keys and parameters", () => {
    const wrong = () => {
      // @ts-expect-error -- No such key.
      t("settings.nothing");
      // @ts-expect-error -- The parameter is missing.
      t("settings.titleOf");
      // @ts-expect-error -- Another name.
      t("settings.titleOf", { title: "Theme" });
      // @ts-expect-error -- Not a number.
      t("settings.search.count", { count: "1" });
      // @ts-expect-error -- It takes none.
      t("settings.title", { page: "Theme" });
    };
    expect(wrong).toBeTypeOf("function");
  });
});

describe("the language", () => {
  it.each([
    [["ko-KR", "en-US"], "ko"],
    [["ko"], "ko"],
    [["en-GB"], "en"],
    [["fr-FR", "ko-KR"], "en"],
    [["kok"], "en"],
  ])("of a browser in %j is %s", async (languages, expected) => {
    browser(...languages);
    await prepareLocale();
    expect(locale()).toBe(expected);
    expect(document.documentElement.lang).toBe(expected);
  });

  it("chosen here comes before the browser's, also after a reload", async () => {
    browser("ko-KR");
    await setLocale("en");
    await prepareLocale();
    expect(locale()).toBe("en");
    await setLocale("system");
    await prepareLocale();
    expect(locale()).toBe("ko");
  });

  it("follows the browser only while the system's is chosen", async () => {
    browser("en-US");
    await prepareLocale();
    await setLocale("system");
    browser("ko-KR");
    window.dispatchEvent(new Event("languagechange"));
    await vi.waitFor(() => {
      expect(locale()).toBe("ko");
    });
    await setLocale("en");
    window.dispatchEvent(new Event("languagechange"));
    await Promise.resolve();
    expect(locale()).toBe("en");
  });

  it("is the last one of two quick changes", async () => {
    await Promise.all([setLocale("ko"), setLocale("en")]);
    expect(locale()).toBe("en");
    expect(localStorage.getItem("croffle.language")).toBe("en");
  });

  it("changes what is on the page, and keeps what was typed", async () => {
    const Deep = memo(function Deep() {
      const t = useT();
      const title = useMemo(() => t("settings.title"), [t]);
      return <p>{title}</p>;
    });
    function Page() {
      useLocale();
      return (
        <>
          <h1>{t("settings.language")}</h1>
          <Input aria-label="Draft" defaultValue="" />
          <Deep />
        </>
      );
    }
    render(<Page />);
    const draft = screen.getByRole<HTMLInputElement>("textbox");
    draft.value = "Hello";
    await act(() => setLocale("ko"));
    expect(screen.getByRole("heading")).toHaveTextContent("언어");
    expect(screen.getByText("설정")).toBeInTheDocument();
    expect(screen.getByRole("textbox")).toBe(draft);
    expect(draft).toHaveValue("Hello");
  });
});

it("formats dates and lists in the language, made once per module", async () => {
  browser("en-GB", "ko-KR");
  const day = dateFormat({ dateStyle: "long", timeZone: "UTC" });
  const list = listFormat();
  const ago = relativeTimeFormat();
  await setLocale("en");
  expect(day(0)).toBe("1 January 1970");
  expect(list(["A", "B"])).toBe("A and B");
  expect(ago(-3, "minute")).toBe("3 minutes ago");
  await setLocale("ko");
  expect(day(0)).toBe("1970년 1월 1일");
  expect(list(["A", "B"])).toBe("A 및 B");
  expect(ago(-3, "minute")).toBe("3분 전");
});
