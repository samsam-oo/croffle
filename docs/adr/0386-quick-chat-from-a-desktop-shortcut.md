# 0386 — Quick chat from a desktop shortcut

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner-approved on 2026-12-31: build quick chat in the Mac and Windows
  apps, using the approved input and bot-picker pictures and transcript
  alternative B. The shortcut, changeable in Settings, opens a small window;
  follow-up questions stay there and Open in app continues the same chat.
- Drafted for this change, not approved individually: the native commands,
  window lifecycle and security contract below. Approval of the direction and
  pictures does not accept this ADR as a whole or verify the implementation.
- Amends in part [0018](0018-m4-app-client-shell-and-device-credentials.md)
  (one engine window and main-only native commands),
  [0355](0355-a-menu-on-every-right-click-and-shortcuts-to-change.md)
  (a device shortcut can act outside the app) and
  [0363](0363-when-messages-were-sent.md) (time placement in quick chat only).
  Their texts are unchanged.

## Context

Opening the full app is unnecessary for a short question to a bot. The owner
confirmed a small desktop window, with a bot picker and a one-column
conversation: the time beside the name, question and answer on the same left
edge, only history scrolling and the message field staying in place. The same
transcript layout applies on Windows. Existing chat parts, sending paths and
English/Korean text are reused, not a separate chat protocol.

## Decision

1. **Mac and Windows apps only.** While the paired app is running,
   Option+Shift+Space on Mac or Ctrl+Alt+Space on Windows opens quick chat.
   Settings → Shortcuts changes or clears it on this device. If the operating
   system refuses registration, the app shows a clear message; a saved choice
   is not proof that registration succeeded. Pressing again focuses the
   existing quick window instead of creating another.
2. **A real conversation.** Choose bots, send a question, read the answer and
   ask follow-ups in the same chat. Changing recipients starts a new chat.
   Open in app brings the main window forward and selects that chat, without
   sending the message again. Before the first send it can select the bots of
   a new draft instead.
3. **Unsent text is not handed off.** Open in app sends only a chat number or
   bot numbers. If there is unsent text, quick chat hides and keeps that text
   in its own memory; the shortcut brings it back. Without unsent text it
   closes. Closing the window or ending the app is not durable draft storage.
4. **One trusted engine.** The secondary window, `quick-chat`, loads `/` at
   the active engine origin without URL parameters. It cannot pair or choose
   another server. Its platform and quick-window markers select the interface,
   not authority.
5. **Narrow native authority.** Only the paired main page registers the global
   shortcut through `set_quick_chat_shortcut`; `null` disables it and an OS
   refusal rejects the call. The secondary has a dedicated scoped capability
   for read-only `load_key` and `load_preferences`, and `quick_chat_window`
   for fixed input, picker, chat, open and window-control actions. It also
   permits Tauri core dragging and internal toggle-maximize for drag regions.
   It cannot save or clear credentials, save preferences, register shortcuts
   or use the main page's other native commands. Native authorization checks
   the calling
   window and the exact active origin; DOM markers are not permission checks.
6. **Identifiers, not content.** The open handoff to the main page contains
   only `chatId` and `botIds`, never draft text, message content, credentials
   or an arbitrary URL. These identifiers select a view, not grant access:
   normal engine authentication and workspace checks still apply.

## Alternatives considered

- **Always open the main app.** Not chosen: the approved design is a small
  window for both a first question and follow-ups.
- **Transcript alternative A.** Not chosen by the owner; alternative B is the
  approved layout.
- **Transfer draft text through a URL or open event.** Not chosen in this
  proposal: keep content out of navigation and handoff payloads, and retain
  unsent text in the quick window instead.
- **Give the secondary all main-window commands.** Not chosen in this proposal:
  reading the active credential to chat does not need authority to change
  pairing, servers, preferences or the linked node.

## Consequences

- This adds another engine-origin page that can read the active device key.
  It is not a sandbox against a compromised engine or injected same-origin
  script. Plain HTTP has the same interception and script-injection risks as
  the main app; see [security notes](../security.md#desktop-quick-chat).
- Quick chat grants no new bot permissions and adds no persistent chat or
  draft storage. Existing sending, history, approvals and revocation apply.
- App and engine web client both need the change. A web rendering or automated
  check cannot establish global registration, OS refusal handling, focus,
  native window controls or display scaling on real Mac and Windows systems.
  Those real-OS behaviors are unverified here; approval is not verification.

## Open questions

- Whether the project owner accepts the drafted details.
- Real macOS and Windows verification of registration and conflicts, focus,
  window controls, input methods and display scaling; tracked with the limits
  in [CONTEXT.md](../../CONTEXT.md#current-status).
