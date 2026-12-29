import { reveal } from "./text";

/**
 * Schemes whose links stay text, beside those that start with `ms-cxh`. The
 * same as `REFUSED` in `native/src/links.rs`, which says why and compares the
 * two in a test: the app opens none of them.
 */
const REFUSED_SCHEMES: readonly string[] = [
  "about",
  "blob",
  "data",
  "file",
  "filesystem",
  "jar",
  "javascript",
  "vbscript",
  "view-source",
  "ws",
  "wss",
  "asset",
  "ipc",
  "tauri",
  "afp",
  "cifs",
  "dav",
  "davs",
  "ftp",
  "ftps",
  "nfs",
  "sftp",
  "smb",
  "tftp",
  "webdav",
  "webdavs",
  "hcp",
  "ldap",
  "ldaps",
  "ms-appinstaller",
  "ms-msdt",
  "ms-officecmd",
  "search",
  "search-ms",
  "shell",
  "applescript",
  "disk",
  "disks",
  "help",
  "ie.http",
  "iehistory",
  "ierss",
  "mk",
  "moz-icon",
  "ms-help",
  "nntp",
  "res",
  "vnd.ms.radio",
  "itms-services",
  "x-man-page",
  "android-app",
  "content",
  "intent",
  "url",
  "localhost",
];

/** The longest address the app passes on. */
const MAX_LENGTH = 8192;

/** Escaped control characters other than tabs and line breaks. */
const ESCAPED_CONTROL = /%(?:0[0-8bcef]|1[\da-f]|7f)/iu;

/**
 * The href of a link that may be followed, normalized; null for anything
 * else, whose text stays as written. That is an absolute http(s) URL without
 * user information, or an address for another app, such as `mailto:` or
 * `slack://`, neither with hidden characters.
 */
export function safeHref(url: string): string | null {
  // One letter is a Windows drive; `example.com:8080` has no scheme.
  const scheme = /^([a-z][a-z\d+.-]+):\S/iu.exec(url)?.[1]?.toLowerCase();
  if (
    scheme === undefined ||
    /^[^:]*\.[^:]*:\d/u.test(url) ||
    REFUSED_SCHEMES.includes(scheme) ||
    scheme.startsWith("ms-cxh") ||
    reveal(url, true).some((segment) => segment.hidden)
  ) {
    return null;
  }
  const parsed = URL.parse(url);
  if (parsed === null || parsed.href.length > MAX_LENGTH) {
    return null;
  }
  if (scheme === "http" || scheme === "https") {
    return /^https?:\/\//iu.test(url) &&
      parsed.username === "" &&
      parsed.password === ""
      ? parsed.href
      : null;
  }
  return ESCAPED_CONTROL.test(parsed.href) ? null : parsed.href;
}
