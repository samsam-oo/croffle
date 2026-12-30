import type { Area } from "../messages";

export default {
  "accounts.title": "AI Accounts",
  "accounts.description": "Connect signed-in AI accounts to your bots' models.",
  "accounts.connected": "Connected accounts",
  "accounts.description.order":
    "Connect more than one account from the same provider. Choose each bot's models and account order in Bot settings.",
  "accounts.add": "Add account",
  "accounts.empty": "No accounts yet.",
  "accounts.stale": "Could not refresh the AI accounts.",
  "accounts.cancel": "Cancel",

  "accounts.named": "Account {name}",
  "accounts.actions": "Actions for {name}",
  "accounts.signIn": "Sign in",
  "accounts.signIn.again": "Sign in again",
  "accounts.signIn.label": "Sign in {name}",
  "accounts.signedIn": "{name} is signed in.",
  "accounts.signedOut": "{name} is signed out.",
  "accounts.check": "Check status",
  "accounts.check.label": "Check {name}",
  "accounts.checking": "Checking…",
  "accounts.rename": "Rename",
  "accounts.rename.label": "Rename {name}",
  "accounts.rename.field": "New name",
  "accounts.renaming": "Renaming…",
  "accounts.renamed": "Renamed to {name}.",
  "accounts.remove": "Remove",
  "accounts.remove.label": "Remove {name}",
  "accounts.remove.question": "Remove {name}?",
  "accounts.remove.confirm": "Remove account",
  "accounts.remove.keep": "Keep",
  "accounts.removing": "Removing…",
  "accounts.removed": "{name} was removed.",

  "accounts.new": "New account",
  "accounts.new.provider": "Provider",
  "accounts.new.name": "Account name",
  "accounts.new.confirm": "Add and sign in",

  "accounts.login.close": "Close sign-in",
  "accounts.login.cancel": "Cancel sign-in",
  "accounts.login.done": "Done",
  "accounts.login.steps": "Sign-in steps",
  "accounts.login.stage.prepare": "Prepare",
  "accounts.login.stage.signIn": "Sign in",
  "accounts.login.stage.verify": "Verify",
  "accounts.login.stage.done": "Done",
  "accounts.login.stage.finished": ", done",
  "accounts.login.stage.stopped": ", stopped",
  "accounts.login.creating": "Creating the account…",
  "accounts.login.starting": "Starting sign-in…",
  "accounts.login.waiting": "Waiting for sign-in…",
  "accounts.login.verifying": "Verifying the connection…",
  "accounts.login.stopping": "Stopping sign-in…",
  "accounts.login.cancelled": "Sign-in cancelled.",
  "accounts.login.failed": "Sign-in did not finish.",
  "accounts.login.connected": "{provider} is connected",
  "accounts.login.open": "Open sign-in page",
  "accounts.login.open.failed":
    "Could not open your browser. Copy the sign-in link below.",
  "accounts.login.code": "Code to enter",
  "accounts.login.code.copy": "Copy code",
  "accounts.login.link": "Sign-in link",
  "accounts.login.link.copy": "Copy link",
  "accounts.login.copied": "Copied.",
  "accounts.login.copy.refused":
    "The browser refused to copy. Copy the selected text yourself.",
  "accounts.login.pageCode": "Code from the sign-in page",
  "accounts.login.pageCode.submit": "Submit code",

  "accounts.problem.engine": "The engine is unavailable right now.",
  "accounts.problem.engine.retry":
    "The engine is unavailable right now. Try again.",
  "accounts.problem.engine.restart":
    "The engine is unavailable right now. Start the sign-in again.",
  "accounts.problem.tool":
    "The sign-in tool is not available on this engine right now.",
  "accounts.problem.check": "Could not check the account right now. Try again.",
  "accounts.problem.files":
    "Could not delete the sign-in files, so the account was kept. Try again.",
  "accounts.problem.name":
    "Use 1 to 48 letters, digits, spaces, dots, - and _.",
  "accounts.problem.code":
    "The code was refused. Copy it again from the sign-in page.",
  "accounts.problem.refused":
    "The engine refused this. Reopen Settings and try again.",
  "accounts.problem.inUse": "This account is in use. Try again later.",
  "accounts.problem.busy": "This account is busy. Try again shortly.",
  "accounts.problem.ended": "This sign-in has ended. Start it again.",
  "accounts.problem.gone": "This account no longer exists.",
  "accounts.problem.device":
    "Only the device that started this sign-in can continue it.",
  "accounts.problem.limited": "Too many attempts. Wait a moment and try again.",
  "accounts.problem.failed": "Sign-in failed. Try again.",
  "accounts.problem.keptNew": "The new account was kept in Settings.",
  "accounts.problem.notRemoved":
    "Could not delete the new account. Remove it in Settings.",
} as const satisfies Area<"accounts">;
