import { describe, expect, it } from "vitest";

import { safeHref } from "./safeHref";

describe("safeHref", () => {
  it.each([
    ["https://example.com", "https://example.com/"],
    ["HTTP://Example.com/a?b#c", "http://example.com/a?b#c"],
    ["mailto:ada@example.com", "mailto:ada@example.com"],
    ["tel:+123456", "tel:+123456"],
    ["SLACK://channel?id=C1", "slack://channel?id=C1"],
    ["com.example.app:/callback", "com.example.app:/callback"],
    ["ssh://ada@example.com", "ssh://ada@example.com"],
    [
      "mailto:ada@example.com?body=a%0D%0Ab",
      "mailto:ada@example.com?body=a%0D%0Ab",
    ],
  ])("follows %s", (url, href) => {
    expect(safeHref(url)).toBe(href);
  });

  it.each([
    ["a script", "javascript:alert(1)"],
    ["a script in capitals", "JavaScript:alert(1)"],
    ["a script split by a tab", "java\tscript:alert(1)"],
    ["a script after a space", " javascript:alert(1)"],
    ["inline content", "data:text/html,hello"],
    ["a file", "file:///etc/hosts"],
    ["a Windows drive", "C:\\Windows"],
    ["a network share", "smb://host.example.com/share"],
    ["a Windows handler", "ms-msdt:/id"],
    ["a family of Windows handlers", "ms-cxh-full://0"],
    ["the app's own scheme", "tauri://localhost/"],
    ["a relative address", "/settings"],
    ["a host without a scheme", "example.com:8080/a"],
    ["a local host without a scheme", "localhost:8080"],
    ["a scheme alone", "slack:"],
    ["a web address without slashes", "https:example.com"],
    ["a user name", "https://ada@example.com/"],
    ["a password", "https://:secret@example.com/"],
    ["a hidden character", "https://example.com/\u200b"],
    ["a hidden character for an app", "slack://a\u202eb"],
    ["an escaped control character for an app", "slack://a?b=%1B"],
    ["more than the app passes on", `https://example.com/${"a".repeat(8192)}`],
  ])("refuses %s", (_name, url) => {
    expect(safeHref(url)).toBeNull();
  });
});
