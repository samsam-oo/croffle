# 0289 — The installed app is named Croffle

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner
- Owner direction, 2026-12-29 in chat (summarized from Korean): the app is
  named `Croffle`, with a capital C, on Mac, iPhone and Windows. The limits
  below are drafted.

## Context

The installed app was named `croffle`, unlike most apps beside it on a home
screen, in the Start menu or in System Settings.

## Decision

1. **`Croffle` is the app's name to the system and in the app's own text**:
   the Mac's `Croffle.app`, the iPhone's home screen, Windows' Start menu and
   installers, menus, dialogs and system permission requests. Android and
   Linux builds follow, since they share the product name.
2. **What the engine's page calls the app** changes only where the user has to
   find it in the system's settings or in the app's menu.
3. **Identifiers stay**: the bundle identifiers, the `croffle` command, the
   programs `croffle-native` and `croffle-node`, stored keys and settings,
   protocol names, and the project's name in prose. Paired devices stay
   paired. The MSI keeps its earlier upgrade code, which Tauri would otherwise
   derive from the name, so it still replaces an installed `croffle`.

## Alternatives considered

- Renaming the project, the command and identifiers too: not chosen. It would
  lose pairings and macOS permissions, and break scripts and services.

## Consequences

- Release files are named `Croffle.app.tar.gz` and `Croffle_X.Y.Z_x64-…`. No
  release was published under the earlier names.
- An app updated in place by its own updater can keep the folder name
  `croffle.app`. Its displayed name changes.
- Replacing an installed `croffle` on Windows has not been tried.

## Open questions

- Whether this ADR is accepted.
- Whether the rest of the web app should also write `Croffle`.
