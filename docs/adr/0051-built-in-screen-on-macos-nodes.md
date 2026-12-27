# 0051 — Built-in screen preview and takeover on macOS nodes

- Status: proposed
- Amended in part by [0231](0231-mac-screen-permission-checks.md) (proposed): item 9, when to ask macOS.
- Date: 2026-12-20
- Deciders: project owner
- [0212](0212-windows-desktop-and-screen.md) (proposed) supersedes
  item 1's Windows exclusion. Linux still needs a VNC server.
- Supersedes, in part: [0008](0008-screen-control-and-viewing.md) for
  macOS nodes only: its open question on the macOS viewing approach is
  answered, and its rejected alternative "native screen capture and input
  ourselves" no longer holds there for the live view and the user's
  takeover. Screen control by the AI agent through Cua Driver, VNC with
  noVNC for the OLLO Linux VM image, and the rest of 0008 stand.
- Amends, in part: [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 7 (on macOS the node serves the relayed RFB stream itself unless
  `CROFFLE_VNC_PORT` is set) and item 4 (on macOS the node offers
  `screen` when `CROFFLE_NODE_SCOPES` is unset), and
  [0022](0022-node-onboarding.md) item 4 ("Scopes still default to
  `shell,files`") on macOS and item 2, where the macOS install line now
  starts with `MACOSX_DEPLOYMENT_TARGET=14.0`. The wire contract of 0017 item 3, the engine
  relay, the scope checks, and the noVNC viewer of
  [0018](0018-m4-app-client-shell-and-device-credentials.md) item 5 do not
  change.
- Amended in part by: [0102](0102-stdio-commands-entered-in-the-app.md)
  (proposed), only item 4: the default scopes also include `mcp`, on macOS
  and elsewhere.
- Amended in part by:
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) (proposed), only
  item 9: in the desktop app the user can allow both permissions before the
  first use.
- Superseded in part by: [0058](0058-ai-screen-observation-through-cua-driver.md)
  (proposed): item 3's "the AI agent gets no screenshots", which was a
  drafted carry-over from 0017, not part of the owner's direction
  below; the agent now looks through Cua Driver. The agent still never
  uses this built-in stream or its takeover input. The rest stands.
- Superseded in part by: [0069](0069-cua-driver-bundled-with-the-macos-node.md)
  (proposed): item 3's "operator-installed Cua Driver
  (`CROFFLE_CUA_DRIVER`, off by default)"; the Mac installer can bring
  the signed Cua Driver app (since the proposed
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) a ready-to-run
  bundle has it beside the node), and `croffle-node run --computer-use`
  turns it on. AI control stays off unless the user chooses it, and
  still never uses this built-in stream. The rest stands.
- Note: on 2026-12-20 the owner asked why a Mac node needed a local VNC
  server at all, then approved this direction (summarized;
  owner-directed): on macOS the node captures the screen itself with
  ScreenCaptureKit, the user's own control ("Take over") posts input with
  CoreGraphics `CGEvent`, the node builds the RFB stream internally, the
  app keeps its noVNC viewer, the AI agent keeps Cua Driver, the Linux VM
  keeps VNC, and macOS comes first, with takeover working right away. The
  app's Screen grant and the macOS permissions stay required. Everything
  else below is a drafted default chosen while implementing it.

## Context

The screen relay of [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
item 7 connects to a VNC server on the node's loopback, and
[0008](0008-screen-control-and-viewing.md) left open how a macOS node gets
one. A Mac user who paired a node from the app and granted Screen saw only
"The node is offline or does not offer its screen.": the node offered
`shell,files` by default and had no VNC server to relay to. Asking every
Mac user to install, secure, and configure a VNC server is the setup step
the owner rejected.

The relay, the one-viewer rule, the `screen` scope, and the noVNC viewer
with its preview and "Take over" already exist. What a Mac lacks is the
other end of the RFB stream.

## Decision

1. **Built-in screen on macOS (owner-directed).** On macOS, with no
   `CROFFLE_VNC_PORT` set, `croffle-node` itself answers the relayed
   stream: it captures the screen with ScreenCaptureKit, encodes it as
   RFB, and posts the user's takeover input as CoreGraphics `CGEvent`s.
   No external VNC server, listening port, or VNC password is involved.
   Linux and Windows nodes keep the loopback VNC relay unchanged; native
   capture there is not decided.
2. **Same relay and viewer (owner-directed).** The engine relays the
   stream exactly as before (`open`, `opened`, `rfb`, `close`; one viewer
   per node; device and grant checked again every 2 s) and the app's
   noVNC viewer shows it. No wire, engine, or web contract changes for it.
3. **AI control unchanged (owner-directed).** `/computer` actions and the
   agent's screen input still go only through an operator-installed Cua
   Driver (`CROFFLE_CUA_DRIVER`, off by default). The built-in screen is
   for people: the AI agent gets no screenshots and no access to the
   takeover input path.
4. **Scopes (drafted).** On macOS, an unset `CROFFLE_NODE_SCOPES` means
   `shell,files,screen`; elsewhere it stays `shell,files`. An explicit
   value, including `none`, is always honored, and the engine grant is
   still required: the effective scopes are the grant intersected with
   the node's list, as before.
5. **VNC as an explicit override (drafted).** On macOS a valid
   `CROFFLE_VNC_PORT` selects the old loopback VNC relay instead of the
   built-in screen. A set but invalid value (empty, not a port, not
   UTF-8) fails closed: every `open` is answered with `close`, with no
   fallback to the built-in screen, and `croffle-node run` keeps running.
6. **What is captured (drafted).** The primary display only, with the
   pointer, scaled to keep its aspect ratio within 1280 × 800 logical
   points and never enlarged, at most 20 frames per second. The node
   answers `opened` only after the first frame, within 5 s. A
   non-incremental update request gets the whole screen; an incremental
   one waits for a new picture and gets only the changed rectangles.
   While macOS reports the screen idle the last picture stays.
   Capture stops when the stream ends; a capture error, or macOS
   reporting the screen blank or suspended (for example asleep), ends
   the stream at once. No audio and no clipboard: the node never sends
   clipboard text, and text the viewer sends is read and discarded.
7. **RFB server (drafted).** RFB 3.8 only, security type None (the relay
   has already authenticated the device and checked the `screen` grant),
   the desktop name `croffle macOS`, encodings Raw and Zlib, and only
   32-bit, depth-24 true color pixel formats (little-endian red 16,
   green 8, blue 0 by default), which is what noVNC uses. Update requests
   must lie inside the framebuffer; any client message other than
   SetPixelFormat, SetEncodings, FramebufferUpdateRequest, KeyEvent,
   PointerEvent, and ClientCutText ends the stream. Pointer positions are
   clamped to the framebuffer and mapped onto the primary display. Pixels,
   keys, and pointer input are never logged.
8. **Takeover input (drafted).** Pointer buttons, wheel, and X11 keysyms
   from noVNC become `CGEvent` mouse, scroll, and keyboard events on the
   primary display. When the stream ends, the node releases every key and
   button it still holds. Leaving "Take over" in the app sends one key-up
   of the X11 `VoidSymbol` keysym (`0x00ffffff`), only to a desktop named
   `croffle macOS`, which the node takes as "release everything"; noVNC
   drops the key-ups of keys still held when it switches back to
   view-only. This uses an existing RFB message; the croffle wire is
   unchanged.
9. **macOS permissions on first authorized use (drafted).** The node
   asks for nothing at start. Every authorized `open` checks Screen
   Recording and, if it is missing, asks macOS to prompt; that stream
   then ends without `opened`, and the node prints one fixed line on
   stderr saying to allow it in System Settings and restart the node.
   The first takeover input of a stream checks Accessibility the same
   way; without it the node posts nothing and ends the stream, and a
   view-only preview never needs it. The node never changes or bypasses
   these system permissions and persists no authorization of its own;
   each new stream checks again. It logs no screen contents or input.
10. **Build (drafted).** macOS-only dependencies of the Apache-2.0 node:
    `screencapturekit` 12.0.2 (feature `macos_14_0`, for safe access to
    BGRA frame data, with a Swift bridge built by its build script),
    `core-graphics` 0.25.0 (features `catalina` and `highsierra`),
    `macos-accessibility-client` 0.0.2 (Apache-2.0), `flate2` 1.1.11
    for Zlib, and `xkeysym` 0.2.1 (MIT, Apache-2.0, or Zlib) for keysym
    mapping, the last two also test dependencies on every host; the
    others are MIT or Apache-2.0, so the node's license boundary of
    [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item 1
    holds. Building on a Mac needs Apple's
    Swift tools 5.9 or later and a macOS 14 or later SDK (Xcode or the
    Command Line Tools; full Xcode is recommended), with
    `MACOSX_DEPLOYMENT_TARGET=14.0`;
    the node's screen needs macOS 14 or later. The RFB server and the Zlib
    and pixel encoder are portable and tested on every host; the capture
    and input code compiles on macOS only.

## Alternatives considered

- Keep requiring a VNC server on the Mac (macOS Screen Sharing or a
  third-party server): rejected by the owner; it is extra setup, a
  listening service, and a separate password for what the node can do
  itself.
- Native capture and input on every platform at once (Windows Graphics
  Capture, PipeWire or X11): not chosen now; macOS first, and the Linux
  VM keeps VNC per [0008](0008-screen-control-and-viewing.md).
- Cua Driver for the takeover input or the view: not chosen; 0008 keeps
  Cua Driver for the agent's actions only, and it is not a video stream.
- A new screen protocol and viewer instead of RFB: not chosen; RFB keeps
  the engine relay, the wire, and the noVNC viewer unchanged.
- VNC authentication inside the built-in server: not chosen; the engine
  already authenticates the device and the grant, and a second password
  would protect nothing more on that path.
- Asking for Screen Recording and Accessibility when the node starts:
  not chosen; nothing is requested before a paired device with a Screen
  grant actually opens the screen or takes over.

## Consequences

- A Mac node shows its screen once it is rebuilt, restarted, granted
  Screen in the app, and allowed Screen Recording; takeover additionally
  needs Accessibility. No VNC server or `CROFFLE_VNC_PORT` is needed.
- Because `screen` is offered by default on macOS, the app's grant is the
  only gate a Mac user must pass before every active device can see the
  whole primary display and, with Accessibility, act on it as the logged-in
  user. Preview and "Take over" are states of the app's viewer, not a
  separate trust boundary: the node accepts input from whichever
  authorized viewer holds the stream.
- macOS usually attributes Screen Recording and Accessibility to the app
  that started the node (Terminal, iTerm2, and so on), so the grant also
  covers every other program that app runs.
- The Linux quality runner and CI test the RFB server, the encoder, and
  the input mapping, but they do not compile or run the macOS capture and
  input code. No real Mac capture, input, permission prompt, Retina or
  multi-display setup, or performance has been verified.
- Windows and Linux nodes still need a loopback VNC server for viewing.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Native viewing on Windows and Linux nodes, and whether the Linux VM
  image moves off VNC.
- Displays other than the primary one, the size limit, frame rate, and
  whether the node should show that a screen is being viewed or
  controlled.
- macOS 12.3 and 13, which ScreenCaptureKit supports but this build does
  not, since it uses the macOS 14 frame access.
- Whether `screen` should stay offered by default on macOS once Cua
  Driver is configured, given automatic approval of `/computer`
  ([0046](0046-automatic-approval-by-default.md)).
- A signed, notarized node with its own permission identity instead of
  the terminal's.
