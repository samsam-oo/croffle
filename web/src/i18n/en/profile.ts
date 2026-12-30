import type { Area } from "../messages";

export default {
  "profile.back": "Back",
  "profile.updated": "Updated {time}",
  "profile.view.read": "Read",
  "profile.view.sources": "Sources",
  "profile.view.history": "History",
  "profile.document.empty": "Nothing saved here yet.",
  "profile.version": "Version {version}",
  "profile.version.current": "Current",
  "profile.version.toCurrent": "Current version",
  "profile.version.earlier": "Earlier version · Read only",
  "profile.version.newer": "Newer",
  "profile.version.older": "Older",
  "profile.version.limit": "Older versions are outside the browsing limit.",
  "profile.range": "{from}–{to} of {total}",
  "profile.pager.previous": "Previous",
  "profile.pager.next": "Next",
  "profile.pager.end": "No more items",
} as const satisfies Area<"profile">;
