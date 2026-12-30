import type { Area } from "../messages";

export default {
  "pairing.cancel": "Cancel",
  "pairing.join.title": "Create your account",
  "pairing.join.name": "Display name",
  "pairing.join.nameInvalid":
    "Use at most 80 bytes for the display name, without control characters.",
  "pairing.join.username": "Username",
  "pairing.join.usernameExample": "@username",
  "pairing.join.usernameHint": "3–32 letters (a–z), digits or underscores",
  "pairing.join.creating": "Creating account…",
  "pairing.join.create": "Create account",
  "pairing.join.taken": "That username is taken. Choose another username.",
  "pairing.join.profile": "Check your display name and username and try again.",
  "pairing.join.limited":
    "Too many pairing attempts. Wait a minute and try again.",
  "pairing.join.unavailable":
    "The server couldn’t confirm account creation. Check your connection and try again.",
  "pairing.join.setup":
    "Ask the server operator to enable member accounts, then try again.",
  "pairing.opening.label": "Opening link",
  "pairing.opening": "Opening link…",
  "pairing.openFailed": "Couldn’t open your link",
  "pairing.notPaired": "This device is not paired",
  "pairing.enterLink": "Enter pairing link",
  "pairing.openingSetup": "Opening server setup",
  "pairing.server": "Server",
  "pairing.server.current": "Current server",
  "pairing.server.change": "Change server…",
  "pairing.title": "Sign in to Croffle",
  "pairing.appWaits": "An app wants to connect to one of your bots.",
  "pairing.choose": "On your signed-in device, choose {path}.",
  "pairing.choose.path": "Settings → Devices → Pair another device",
  "pairing.pasteLink": "Paste a link",
  "pairing.setup": "Server setup",
  "pairing.setup.run": "Run this on the engine host:",
  "pairing.setup.address":
    "Replace {placeholder} with the server address shown here.",
  "pairing.setup.paste": "Then paste the printed link above.",
  "pairing.setup.open": "Then open the printed link in this browser.",
  "pairing.form.link": "Pairing link or token",
  "pairing.form.missing": "Paste a pairing link or token first.",
  "pairing.pair": "Pair device",
  "pairing.scan": "Scan QR code",
  "pairing.scan.photo": "QR code photo",
  "pairing.scan.usePhoto": "Use a photo",
  "pairing.scan.reading": "Reading photo…",
  "pairing.scan.camera": "Camera preview",
  "pairing.scan.confirm": "Pair this device?",
  "pairing.scan.unreadable":
    "Couldn’t read a QR code. Try a clearer photo or paste the link.",
  "pairing.scan.wrongCode":
    "Not a pairing code. Scan the code from Pair another device.",
  "pairing.scan.otherServer": "This code is for a different server.",
  "pairing.scan.denied":
    "Camera access denied. Allow it, use a photo or paste the link.",
  "pairing.scan.unavailable":
    "Live camera unavailable. Use a photo or paste the link.",
  "pairing.scan.expired":
    "This code has expired. Get a new code from Pair another device.",
  "pairing.ended.suspended": "Account suspended",
  "pairing.ended.replaced": "Pairing changed",
  "pairing.ended.suspended.hint":
    "Contact an administrator to restore access, then reload.",
  "pairing.ended.replaced.hint":
    "Reload to use the current pairing or pair again.",
  "pairing.ended.link": "Pairing link",
  "pairing.ended.question": "Pair again with the link you opened?",
  "pairing.ended.ignore": "Ignore",
  "pairing.ended.again": "Pair again",
  "pairing.ended.reload": "Reload",
} as const satisfies Area<"pairing">;
