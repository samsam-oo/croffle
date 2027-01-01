/**
 * Which ended sessions the user looked at, kept on this device like the widths
 * of the panes: their numbers and times only, in localStorage.
 */
const ENTRY = "croffle.work-seen";
/** Older ones no longer show by themselves. */
const MAX = 200;

export function loadSeen(): ReadonlySet<string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(ENTRY) ?? "[]");
    return new Set(
      Array.isArray(value)
        ? value.filter((one): one is string => typeof one === "string")
        : [],
    );
  } catch {
    return new Set();
  }
}

export function saveSeen(seen: ReadonlySet<string>): void {
  try {
    localStorage.setItem(ENTRY, JSON.stringify([...seen].slice(-MAX)));
  } catch {
    // Without storage they show again after a reload.
  }
}
