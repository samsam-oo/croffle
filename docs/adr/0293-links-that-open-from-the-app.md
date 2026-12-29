# 0293 — Links that open from the app

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  links do not open when tapped or clicked on iPhone, Mac and Windows. On
  iPhone they should open in the system's browser inside the app, on Mac in
  the ordinary browser, and links with an app's own scheme must open too.
  Everything below is drafted by an agent and not approved individually.
- Amends in part (all proposed):
  - [0018](0018-m4-app-client-shell-and-device-credentials.md) item 6: a
    refused new window or navigation can now open outside the window;
  - [0041](0041-chat-markdown-and-formatting.md) item 3: links other than
    `http` and `https` in chat Markdown;
  - [0232](0232-ai-sign-in-from-the-app-window.md): its reason against a
    general way to open links. Its command is unchanged, like those of
    [0095](0095-composio-pages-from-the-app-window.md) and
    [0134](0134-mcp-sign-in-from-the-app-window.md).

## Context

Every link out of croffle asks for a new window. The app's shell refused all
of them and all navigation to other origins, so a click did nothing. Chats
also showed links such as `slack://…` or `mailto:…` as plain text.

A link's text and address can come from an AI, another person, or a page that
a bot read. Over plain HTTP someone on the network can also change the page.

## Decision

1. **The window still goes nowhere.** The shell keeps refusing the new window
   or navigation, and hands the address to the system instead. It does so only
   while the main window shows the started page of the open engine, never for
   the launcher, and never for the address of an engine opened since the app
   started: the page history can lead back to those, also with a used pairing
   link.
2. **One policy decides** (`native/src/links.rs`):

   | Class | Addresses | Opens |
   |---|---|---|
   | Web | `http`, `https` without user name or password | at once |
   | Direct | `mailto`, `tel` | at once |
   | App | any other scheme that is not refused | after a question |

   An address has at most 8 KiB. Characters that could end an argument of the
   receiving program, such as spaces and quotes, are escaped, and escaped
   control characters other than tabs and line breaks are refused outside of
   web links.
3. **Refused schemes** are listed, with reasons, in `REFUSED` in that file
   only: scripts, inline content and local files, Tauri's own schemes and
   hosts, network file systems, Windows handlers with known abuse, what
   Chrome or Firefox refuse as well, and a few that install apps or wrap
   another address. Croffle registers no scheme of its own.
4. **Where they open.**

   | Platform | Web | Direct | App |
   |---|---|---|---|
   | iPhone | Safari view over the app, in the app's light or dark theme | its app | its app, after an iOS alert |
   | Mac, Windows | default browser | default app | its app, after the app's own dialog |
   | Linux | default browser | default app | its app, after a GTK dialog |
   | Android | default browser | default app | not opened |

5. **The question** names the scheme or the address, shortened to 200
   characters, and is asked for every click. Cancel is the default, and only
   one question is open at a time. If no app opens the link, a short message
   says so, except on Linux and Android.
6. **Chats render such links.** Markdown links with any scheme that is not
   refused become links. Anything else stays text, as before. In angle
   brackets, only `mailto:`, `tel:` and addresses with `://` do, since code
   such as `<std::string>` looks like an address. A bare e-mail address
   becomes a link too.
7. **Links to croffle itself**, such as a copied message link, open the chat
   or Settings page in the app's own window. The system's browser may not be
   paired. In a browser they open a new tab as before.

Addresses are never logged and never returned to the page.

## Alternatives considered

- **A command that opens any address.** Not chosen: the page would need a new
  permission, and links in other places would each have to call it.
- **Allowing only a list of known app schemes.** Not chosen: the owner wants
  app schemes to open, and no list would be complete.
- **Remembering "always allow" per scheme.** Not chosen for now: links are
  written by an AI or by strangers.
- **Opening app links without asking.** Not chosen: one click could then make
  another app act. Browsers ask as well.

## Consequences

- **The installed app must be updated.** An older app still opens nothing.
  The links in chats come with the engine's web client.
- The shell can't prove that a click occurred. A changed page could open web
  pages, a prepared e-mail or a call screen unasked, which 0232 avoided. Other
  apps still need the user's agreement.
- A link's text can differ from where it leads. Only the question for app
  links shows the address first.
- On Mac and Linux an address is briefly visible in the local process list,
  and browsers keep it in their history.
- Mac and iPhone ask the shell about a new window as about a navigation, so a
  page that navigates itself elsewhere opens the browser as well.
- On Linux and Windows a missing app may be reported by the system, or not at
  all.
- **Not verified:** any real iPhone, Mac, Windows PC or Android device. The
  Swift code was not compiled on the Linux machine it was written on. That
  WebKit asks about new windows as navigations was read in its source and
  wry's; that WebView2 reports app schemes as new windows comes from a
  [public report](https://github.com/MicrosoftEdge/WebView2Feedback/issues/3583).

## Open questions

- Whether the project owner accepts the drafted details, above all the
  question before every app link and the list of refused schemes.
- App links on Android, which need a dialog there first.
