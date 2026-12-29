# 0289 — The installed app is named Croffle

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 in chat (summarized from Korean): the app is
  named `Croffle`, with a capital C, on Mac, iPhone and Windows. Later the
  same day: write it that way everywhere, even if pairings break. The limits
  below are drafted.

## Context

The installed app was named `croffle`, unlike most apps beside it on a home
screen, in the Start menu or in System Settings.

## Decision

1. **`Croffle` is the app's name to the system and in the app's own text**:
   the Mac's `Croffle.app`, the iPhone's home screen, Windows' Start menu and
   installers, menus, dialogs and system permission requests. Android and
   Linux builds follow, since they share the product name.
2. **All other text that a person reads, or an AI is told, says `Croffle`**
   where the word is the product's name: the web app with its labels, titles
   and notifications, messages of the engine and the node, the name other
   services show when you sign in to them, and the AI's prompts, guides and
   built-in skills. The permission is **Manage Croffle** everywhere. Text
   already stored, such as chats, is not rewritten.
3. **Identifiers and commands stay lower case**: the bundle identifiers, the
   `croffle` command, the programs `croffle-native` and `croffle-node`,
   service, file and database names, stored keys and settings, addresses,
   environment variables, protocol names, OAuth client IDs, and the AI's
   `croffle` tool. Nobody sees them as the name, and changing them would lose
   data, the permissions macOS has given, and the iPhone's push profile. The
   owner accepted losing pairings, but it wasn't needed: paired devices stay
   paired. The MSI keeps its earlier upgrade code, which Tauri would otherwise
   derive from the name, so it still replaces an installed `croffle`.
4. **In the documentation**, labels and messages quoted from the app, and the
   installed app where it is named, follow. The project's name in running prose
   and in earlier ADRs stays `croffle` for now: other work in progress has
   large changes in those files.

## Alternatives considered

- Renaming the project, the command and identifiers too: not chosen. It would
  lose pairings and macOS permissions, and break scripts and services.

## Consequences

- Release files are named `Croffle.app.tar.gz` and `Croffle_X.Y.Z_x64-…`. No
  release was published under the earlier names.
- An app updated in place by its own updater can keep the folder name
  `croffle.app`. Its displayed name changes.
- Replacing an installed `croffle` on Windows has not been tried.
- macOS lists a node run outside the app as `croffle`, after its program, so
  messages about its permissions name it that way.

## Open questions

- Whether this ADR is accepted.
- Whether the documentation's prose should also write `Croffle`.
