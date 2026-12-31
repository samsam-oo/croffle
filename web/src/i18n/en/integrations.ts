import type { Area } from "../messages";

export default {
  "integrations.cancel": "Cancel",
  "integrations.back": "Back",
  "integrations.edit": "Edit",
  "integrations.keep": "Keep",
  "integrations.saving": "Saving…",
  "integrations.saved": "Saved.",

  "integrations.title": "Apps",
  "integrations.description":
    "Connect app accounts and external tools for your bots.",
  "integrations.connect": "Connect app",
  "integrations.full":
    "All {max} app accounts are in use. Disconnect one to add another.",
  "integrations.loading": "Loading the integrations…",
  "integrations.loadFailed": "Could not load the integrations.",
  "integrations.refreshFailed": "Could not refresh the integrations.",
  "integrations.checkConnection": "Check the connection to the engine.",
  "integrations.setup": "Set up Composio under App provider below.",
  "integrations.empty": "No app accounts yet.",
  "integrations.accounts": "App accounts",

  "integrations.account": "Account",
  "integrations.account.named": "Account {name}",
  "integrations.account.via": "via {provider}",
  "integrations.account.sheet": "Bots, label, and sign-in",
  "integrations.account.held":
    "Still connected at Composio. No bot can use it.",
  "integrations.account.broken":
    "Stopped working. Repair it in Composio, then remove and add it again.",
  "integrations.account.broken.short":
    "Stopped working. Repair it in Composio.",
  "integrations.account.expired": "Sign-in expired. Reconnect needed.",
  "integrations.account.edit": "Edit {name}",
  "integrations.account.signInAgain": "Sign in again",
  "integrations.reconnect": "Reconnect",
  "integrations.reconnect.named": "Reconnect {name}",
  "integrations.label": "Label",
  "integrations.label.save": "Save label",
  "integrations.label.taken": "Another {app} account already has this label.",
  "integrations.access": "Access",
  "integrations.access.title": "Bot access",
  "integrations.access.named": "Access for {name}",
  "integrations.bots": "Bots",
  "integrations.bots.named": "Bots for {name}",
  "integrations.bots.all": "All bots",

  "integrations.disconnect": "Disconnect",
  "integrations.disconnect.named": "Disconnect {name}",
  "integrations.disconnect.question": "Disconnect {name}?",
  "integrations.disconnect.revoke": "Remove and revoke access",
  "integrations.disconnect.keepSignIn": "Remove from Croffle",
  "integrations.disconnect.retry": "Try again to revoke {name}",
  "integrations.forget": "Forget",
  "integrations.forget.named": "Forget {name}",
  "integrations.forget.question":
    "Forget {name}? Delete its sign-in in Composio.",
  "integrations.remove": "Remove",
  "integrations.remove.named": "Remove {name}",
  "integrations.remove.question": "Remove {name} from Croffle?",

  "integrations.added": "Added {name}.",
  "integrations.renamed": "Renamed to {name}.",
  "integrations.reconnected": "Reconnected {name}.",
  "integrations.removed": "Removed {name} from Croffle.",
  "integrations.revoked": "Removed {name} and revoked its access.",
  "integrations.leftover.app":
    "Removed {name}. Remove Composio in your {app} security settings, too.",
  "integrations.leftover.signIn":
    "{done} Composio still holds the earlier sign-in; delete it there.",

  "integrations.provider": "Provider",
  "integrations.provider.title": "App provider",
  "integrations.provider.list": "Providers",
  "integrations.provider.named": "Provider {name}",
  "integrations.provider.project": "{provider} project",
  "integrations.provider.accounts": {
    one: "{count} app account",
    other: "{count} app accounts",
  },
  "integrations.provider.loading": "Loading the provider…",
  "integrations.provider.loadFailed": "Could not load the provider.",
  "integrations.provider.off":
    "Integrations are off. Ask the operator to check the engine’s encryption key.",
  "integrations.provider.add": "Add provider",
  "integrations.provider.added": "Added {name}.",
  "integrations.provider.connect": "Connect Composio",
  "integrations.provider.name": "Provider name",
  "integrations.provider.name.taken": "Another provider already has this name.",
  "integrations.provider.connections": "View connections",
  "integrations.provider.connections.named": "View connections for {name}",
  "integrations.provider.remove": "Remove provider",
  "integrations.provider.remove.named": "Remove provider {name}",
  "integrations.provider.remove.question":
    "Remove {name}? This deletes its key.",
  "integrations.provider.remove.questionAccounts":
    "Remove {name}? This deletes its key and removes these accounts: {accounts}.",
  "integrations.provider.removed": "Removed {name}.",

  "integrations.key": "API key",
  "integrations.key.placeholder": "uak_… or ak_…",
  "integrations.key.checking": "Checking the key…",
  "integrations.key.project": "Developer project",
  "integrations.key.project.link": "Get a key from Composio",
  "integrations.key.personal.hint":
    "Run “composio login”, then copy the key from ~/.composio/user_data.json.",
  "integrations.key.personal.link": "How to get a user API key",
  "integrations.key.missing": "Paste an API key.",
  "integrations.key.malformed":
    "This does not look like an API key. Copy it again.",
  "integrations.key.needsPersonal":
    "This provider uses Composio For You. Paste a user API key (uak_…).",
  "integrations.key.needsProject":
    "This is a user API key, but this provider uses a project API key (ak_…).",
  "integrations.key.replace": "Replace key",
  "integrations.key.replace.named": "Replace key of {name}",
  "integrations.key.replace.title": "Replace the key of {name}",
  "integrations.key.replaced": "Replaced the key of {name}.",
  "integrations.organization": "Organization",
  "integrations.organization.choose": "Choose an organization",
  "integrations.organization.missing": "Choose an organization.",

  "integrations.app": "App",
  "integrations.app.search": "Search, for example Gmail",
  "integrations.app.list": "Apps",
  "integrations.app.loading": "Loading apps…",
  "integrations.app.none": "No apps found.",
  "integrations.app.more": "More apps",
  "integrations.app.moreFailed": "Could not load more. Try again",

  "integrations.existing": "Existing connections",
  "integrations.existing.loading": "Looking for existing connections…",
  "integrations.existing.loadingMore": "Looking for more connections…",
  "integrations.existing.none.personal": "No connections in For You.",
  "integrations.existing.none.project": "No connections in this project.",
  "integrations.existing.unusable":
    "None of these can be added. Use “Connect new”.",
  "integrations.existing.incomplete":
    "Some connections may be missing. {problem}",
  "integrations.existing.added": "Already added",
  "integrations.existing.disabled": "Disabled",
  "integrations.existing.expired": "Expired",
  "integrations.existing.pending": "Pending",
  "integrations.existing.failed": "Failed",
  "integrations.existing.unavailable": "Unavailable",
  "integrations.source": "Connection",
  "integrations.source.existing": "Use existing",
  "integrations.source.new": "Connect new",

  "integrations.new": "New account",
  "integrations.new.title": "Connect an app",
  "integrations.new.connect": "Connect {app}",
  "integrations.new.add": "Add {app}",
  "integrations.new.submit": "Add account",
  "integrations.new.checking": "Checking…",
  "integrations.new.provider.choose": "Choose a provider",
  "integrations.new.provider.gone":
    "This provider was removed. Choose another one.",
  "integrations.new.provider.none":
    "This provider was removed. Close this and add a provider.",
  "integrations.new.provider.back":
    "This provider was removed. Go back and choose another one.",
  "integrations.new.addPersonal": "Add Composio For You",
  "integrations.new.userId": "Composio User ID",
  "integrations.new.userId.hint":
    "Shown in the connection's details in Composio.",
  "integrations.new.userId.missing": "Enter the Composio User ID.",
  "integrations.new.found": "Connected in Composio as {detail}",
  "integrations.new.found.unknown":
    "Composio connection {detail}, owner unknown. Add it only if you know it.",
  "integrations.new.found.twin": "{name} has the same sign-in name.",
  "integrations.signIn": "Sign in to {app}",
  "integrations.signIn.as": "Sign in as {identity}.",
  "integrations.signIn.preparing": "Preparing the sign-in…",
  "integrations.signIn.reconnecting": "Reconnecting…",
  "integrations.signIn.failed": "The sign-in did not finish, or took too long.",
  "integrations.signIn.otherApp": "Choose another app",
  "integrations.signIn.otherAccount": "Use another account",
  "integrations.signIn.known":
    "{identity} is already connected as {name}. Delete the extra sign-in in Composio.",
  "integrations.signIn.done": "Connected as {identity}",
  "integrations.signIn.done.unknown":
    "Signed in to {app}, account unknown. Add it only if you just signed in yourself.",
  "integrations.signIn.unconfirmed":
    "Not confirmed as the same account. It becomes a new account without bots.",

  "integrations.link": "Link: {label}",
  "integrations.link.show": "Show link",
  "integrations.link.show.named": "Show link: {label}",
  "integrations.link.sent":
    "Sent to your web browser. If nothing opened, show the link.",
  "integrations.link.failed":
    "This app could not open your web browser. Show the link.",

  "integrations.failure.access":
    "This device can no longer change integrations.",
  "integrations.failure.limited":
    "Too many requests. Wait a moment and try again.",
  "integrations.failure.unavailable":
    "Composio or the engine could not be reached. Try again.",
  "integrations.failure.unknown": "Something went wrong. Try again.",
  "integrations.failure.changed": "Something changed first. Try again.",
  "integrations.failure.refused":
    "The engine refused this change. The account or a bot may have changed.",
  "integrations.failure.key":
    "Composio no longer accepts this provider's key. Replace the key.",
  "integrations.failure.notDeleted":
    "Composio did not delete the sign-in. Try again.",
  "integrations.failure.notRevoked":
    "Composio did not revoke or delete the sign-in. Try again.",
  "integrations.failure.newKey": "Composio refused this key.",
  "integrations.failure.newKey.organization":
    "Composio refused this key or organization. Check the key and try again.",
  "integrations.failure.newKey.personal":
    "Composio refused this key. Copy it again, or run “composio login”.",
  "integrations.failure.newKey.project":
    "Composio refused this key. Copy a project API key from dashboard.composio.dev.",
  "integrations.failure.otherUser":
    "Use a key of the same Composio user and organization.",
  "integrations.failure.otherProject":
    "Use a key of the same Composio project.",
  "integrations.failure.providersFull":
    "Too many requests, or all {max} providers are in use.",
  "integrations.failure.accountsFull":
    "Too many requests, or all {max} app accounts are in use.",
  "integrations.failure.duplicate":
    "Another account has this label or sign-in. Try another label.",
  "integrations.failure.signInEnded":
    "This sign-in ended or changed. Close this and connect the app again.",
  "integrations.failure.import.duplicate":
    "Another account has this label, or something changed. Try another label.",
  "integrations.failure.import.userId":
    "Composio did not confirm this User ID. Check it.",
  "integrations.failure.import.refused":
    "Composio did not confirm this connection. Go back and choose again.",
} as const satisfies Area<"integrations">;
