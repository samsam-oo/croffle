import type { Area } from "../messages";

export default {
  "connection.takenBack":
    "Messages in this chat were taken back before the engine confirmed it.",
  "connection.badToken":
    "This pairing link is invalid or expired. Ask for a new one.",
  "connection.pairLimited":
    "Too many pairing attempts. Wait a minute and try again.",
  "connection.pairUnavailable":
    "The server could not check this link. Try again shortly.",
  "connection.saveFailed":
    "Could not store the device key. Fix the key store, then pair again.",
  "connection.storeFailed":
    "Could not read the device key store. Unlock it, then try again.",
  "connection.androidStoreFailed":
    "Could not read the device key. Unlock your device and reopen Croffle.",
  "connection.keychainFailed":
    "Could not read Keychain. Unlock it, then try again.",
  "connection.computerFailed":
    "Could not read the saved device key. Reopen the app.",
  "connection.storeUnsupported":
    "No supported key store. Open the link in a browser or the desktop app.",
  "connection.clearFailed":
    "Could not remove the stored device key. Close the app and try again.",
  "connection.unauthorized": "This device is no longer paired. Pair it again.",
  "connection.unreachable": "Cannot reach the engine. Retrying…",
  "connection.unanswered": "The engine did not answer. Trying again…",
  "connection.requestFailed":
    "Cannot reach the engine. Check the connection and try again.",
  "connection.notConnected":
    "Not connected to the engine. Try again once it is online.",
  "connection.unconfirmed":
    "The connection was lost before the engine confirmed it.",
  "connection.attachmentsNotSent": "Its attachments could not be sent.",
  "connection.forbidden": "This device may not do that.",
  "connection.conflict": "Another device already handled this.",
  "connection.limited": "Too many requests. Wait a moment and try again.",
  "connection.invalid":
    "The engine refused this request. Check it and try again.",
  "connection.unavailable":
    "The engine could not finish this request. Try again.",
  "connection.stranded":
    "Could not undo the pairing. On a paired device, revoke the one that never connected.",
  "connection.nodeName":
    "Use a name of 1 to {max} characters, without control characters.",
  "connection.botSignedOut":
    "Bot not created: its AI account is signed out. Sign in or choose another.",
  "connection.botModel":
    "Bot not created: its AI account or model is gone. Choose another.",
  "connection.importRefused":
    "The engine refused the import. Deselect items with credentials or long messages.",
  "connection.importTooLarge":
    "The import is over 32 MiB. Deselect large chats or notes.",
  "connection.importTextTooLarge":
    "The import is over 1 MiB. Shorten the text or select fewer skills.",
  "connection.importUnsupported":
    "This engine cannot import bots. Update it and try again.",
  "connection.importUnconfirmed":
    "Could not confirm the import. Check your bot list before trying again.",
  "connection.notALink": "Paste the pairing link or its 64-character token.",
  "connection.otherEngine":
    "This link is for another engine address. Open it there.",
  "connection.noToken": "This link has no valid pairing token.",
} as const satisfies Area<"connection">;
