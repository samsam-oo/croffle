import type { Area } from "../messages";

export default {
  "channels.title": "Channels",
  "channels.description": "Connect your bots to Discord, Slack and webhooks.",
  "channels.connected": "Connected channels",
  "channels.access.note":
    "People you allow can request work with this bot's permissions. Review its channel scope, memory and tools together.",
  "channels.name": "Name",
  "channels.name.taken": "Another channel already has this name.",
  "channels.copy": "Copy",
  "channels.copyOf": "Copy {label}",
  "channels.copied": "Copied.",
  "channels.copyFailed": "Could not copy. The text is selected.",
  "channels.saving": "Saving…",
  "channels.checking": "Checking…",
  "channels.cancel": "Cancel",
  "channels.keep": "Keep",
  "channels.noBots": "No bots yet.",
  "channels.answeringBot": "Answering bot",
  "channels.belongsTo": "Belongs to",
  "channels.http":
    "HTTP sends credentials unencrypted. Use a trusted network or HTTPS.",

  "channels.provider.discord": "Discord",
  "channels.provider.slack": "Slack",
  "channels.provider.incoming": "Incoming webhook",
  "channels.provider.outgoing": "Outgoing webhook",

  "channels.list.empty": "No channels yet.",
  "channels.list.loading": "Loading the channels…",
  "channels.list.failed": "Could not load the channels.",
  "channels.list.failed.hint": "Check the connection to the engine.",
  "channels.list.stale": "Could not refresh the channels.",
  "channels.list.open": "Open {name}, {provider}",
  "channels.list.removedBot": "A removed bot",
  "channels.list.removed": "Removed {name}.",
  "channels.list.locked":
    "The engine cannot keep credentials now. Check its encryption key.",
  "channels.list.full":
    "All {max} channels are in use. Remove one to add another.",
  "channels.list.needsBot": "Create a bot first.",

  "channels.status.starting": "Starting",
  "channels.status.off": "Off",
  "channels.status.on": "On",
  "channels.status.connected": "Connected",
  "channels.status.connecting": "Connecting",
  "channels.status.reconnecting": "Reconnecting",
  "channels.status.error": "Needs attention",
  "channels.status.error.discord":
    "Turn on Message Content Intent or replace the token.",
  "channels.status.error.other":
    "Check the app's settings or replace the credentials.",
  "channels.status.stopped": "Not running",
  "channels.status.stopped.help":
    "If this stays, its device is no longer paired. Replace the credentials.",

  "channels.reach.none": "no channels yet",
  "channels.reach.all": "all channels",
  "channels.reach.rooms": { one: "{count} channel", other: "{count} channels" },
  "channels.reach.dm": "direct messages",
  "channels.reach.everyone": "Everyone in {where}",
  "channels.reach.blocked": "{reach}, {number} blocked",
  "channels.summary.events": "{bot} works on each event",
  "channels.summary.noSender": "No bot can post yet",
  "channels.summary.senders": {
    one: "{count} bot can post",
    other: "{count} bots can post",
  },
  "channels.summary.closed": "Open to no one yet",
  "channels.summary.some": "Answers some messages",
  "channels.summary.silent": "Does not answer",
  "channels.summary.everything": "Answers everything",
  "channels.summary.mentions": "Answers mentions",
  "channels.summary.keywords": "Answers keywords",
  "channels.summary.nothing": "Answers nothing",
  "channels.summary.dm": "Answers direct messages",

  "channels.tab.answers": "Answers",
  "channels.tab.access": "Access",
  "channels.tab.bots": "Bots",
  "channels.tab.events": "Events",
  "channels.tab.setup": "Setup",
  "channels.tab.unsaved": ", not saved",

  "channels.step.noSender": "No bot can post here yet.",
  "channels.step.chooseBots": "Choose bots",
  "channels.step.noPeople": "No one can use this channel yet.",
  "channels.step.addPeople": "Add people",
  "channels.step.noRooms":
    "Add a channel the bot may read, or turn on direct messages.",
  "channels.step.addRoom": "Add a channel",
  "channels.step.silent": "The bot reads but does not answer yet.",
  "channels.step.noTrigger": "Nothing starts an answer yet.",
  "channels.step.setAnswers": "Set answers",

  "channels.detail.back": "All channels",
  "channels.detail.on": "{name} on",
  "channels.detail.settingsOf": "Settings of {name}",
  "channels.detail.removedBot": "a removed bot",
  "channels.detail.replaced": "Credentials replaced.",
  "channels.detail.setup": "Details",
  "channels.detail.limit": "Limit",
  "channels.detail.credentials": "Credentials",
  "channels.detail.tokens": "Bot tokens",
  "channels.instructions": "Instructions",
  "channels.instructions.long": "Not saved: use at most 8 KB.",
  "channels.instructions.hook":
    "Summarize each new issue and suggest who should take it.",
  "channels.instructions.chat":
    "Help with questions about our product. Keep answers short.",
  "channels.bots.permissions": "Bot permissions",
  "channels.bots.bot": "Bot",
  "channels.bots.access": "Bot access",
  "channels.bots.own": "What bots can do on their own",
  "channels.bots.answers": "Answers here",
  "channels.bots.otherAnswers": "Another bot answers here",
  "channels.events.address": "Send events to",
  "channels.events.how": "How to send events",
  "channels.events.how.post":
    "POST a JSON object, signed in X-Hub-Signature-256 as GitHub does.",
  "channels.events.how.id":
    "Give each event a new X-GitHub-Delivery or X-Delivery-Id.",
  "channels.events.how.network":
    "By default, senders must be on a private network.",
  "channels.switch.chat":
    "Switch from {from} to {to}? Earlier conversations and waiting messages are dropped.",
  "channels.switch.hook":
    "Switch from {from} to {to}? Events still waiting are dropped.",
  "channels.switch.confirm": "Switch bot",
  "channels.remove": "Remove channel",
  "channels.remove.chat": "Remove {name}? This deletes its token and rules.",
  "channels.remove.incoming":
    "Remove {name}? This deletes its address and secret.",
  "channels.remove.outgoing": "Remove {name}? This deletes its address.",
  "channels.remove.confirm": "Remove",
  "channels.remove.conflict": "Something changed first. Try again.",
  "channels.remove.failed": "Could not remove the channel. Try again.",

  "channels.unsaved.refused":
    "Not saved: the engine refused this change. Correct it or undo it.",
  "channels.unsaved.limited":
    "Not saved: too many changes. Try again in a moment.",
  "channels.unsaved.access":
    "Not saved: this device can no longer change channels.",
  "channels.unsaved.unreachable": "Not saved: the engine is unreachable.",
  "channels.unsaved.outdated":
    "Not saved: the channels changed on another device.",

  "channels.add": "Add channel",
  "channels.add.kind": "Kind",
  "channels.add.name.example": "Team server",
  "channels.add.chooseBot": "Choose a bot",
  "channels.add.appTools": "Use app tools",
  "channels.add.memory": "Use memory",
  "channels.add.profile": "Use your profile",
  "channels.add.history": "Read platform history",
  "channels.add.openTo": "Open to",
  "channels.add.allRooms": "All channels",
  "channels.add.everyone": "Everyone",
  "channels.add.answers": "Answers",
  "channels.add.mentions": "Mentions and replies",
  "channels.add.dm": "Direct messages",
  "channels.add.own": "On its own",
  "channels.add.own.none": "Nothing",
  "channels.add.ownOf": "What {bot} can do on its own",
  "channels.add.ownOf.unchosen": "What the bot can do on its own",
  "channels.grant.send": "Send",
  "channels.grant.react": "React",
  "channels.grant.history": "Read history",

  "channels.secret.token": "Bot token",
  "channels.secret.appToken": "App-level token",
  "channels.secret.signing": "Signing secret",
  "channels.secret.signing.hint": "Copy it now. It isn’t shown again.",
  "channels.secret.signing.copy": "Copy signing secret",
  "channels.secret.address": "Webhook address",
  "channels.secret.replace": "Replace",
  "channels.secret.replace.form": "Replace credentials",
  "channels.secret.token.missing": "Paste the bot token.",
  "channels.secret.token.wrong":
    "This does not look like a bot token. Copy it again.",
  "channels.secret.token.slack":
    "Paste the bot token, which starts with xoxb-.",
  "channels.secret.appToken.wrong":
    "Paste the app-level token, which starts with xapp-.",
  "channels.secret.signing.wrong": "Use 32 to 256 characters without spaces.",
  "channels.secret.address.long": "Use at most 1024 characters.",
  "channels.secret.address.missing": "Paste the full https:// address.",
  "channels.secret.address.insecure": "Use an https:// address.",
  "channels.secret.address.extra":
    "Leave out any user name, password, or fragment (#…).",

  "channels.refused.address":
    "The engine refused this. Use a public https:// address.",
  "channels.refused.signing": "The engine refused this signing secret.",
  "channels.refused.discord": "Discord refused this. Copy the token again.",
  "channels.refused.slack": "Slack refused this. Copy both tokens again.",
  "channels.refused.otherBot":
    "This token belongs to another bot, or something changed first.",
  "channels.refused.conflict": "Something changed first. Try again.",
  "channels.refused.connected":
    "This bot is already connected, or another channel has this name.",
  "channels.refused.webhookName": "Another webhook has this name.",
  "channels.refused.slackScope":
    "Slack refused the app-level token. It needs the scope connections:write.",
  "channels.refused.request": "The engine refused this request.",
  "channels.refused.limited":
    "Too many requests, or all {max} channels are in use.",
  "channels.refused.access": "This device can no longer change channels.",
  "channels.refused.platformUnreachable":
    "{provider} or the engine could not be reached. Try again.",
  "channels.refused.unreachable": "The engine could not be reached. Try again.",

  "channels.guide": "How to connect",
  "channels.guide.of": "How to connect {provider}",
  "channels.guide.discord.link": "Discord Developer Portal",
  "channels.guide.discord.create":
    "Create an application and open its Bot page.",
  "channels.guide.discord.token":
    "Turn on Message Content Intent, then reset and copy the token.",
  "channels.guide.discord.invite":
    "Invite the bot with View Channels, Send Messages, Read Message History, and Add Reactions.",
  "channels.guide.discord.threads":
    "For threads, add Create Public Threads and Send Messages in Threads. For uploads, add Attach Files.",
  "channels.guide.discord.private":
    "To keep others from adding it, set Install Link to None, then turn off Public Bot.",
  "channels.guide.slack.link": "Slack app settings",
  "channels.guide.slack.create":
    "Create an app and turn on Socket Mode. Its app-level token needs connections:write.",
  "channels.guide.slack.scopes":
    "Add the bot scopes chat:write, reactions:write, app_mentions:read, channels:history, groups:history (private channels), and im:history (direct messages). For files, add files:write and files:read.",
  "channels.guide.slack.events":
    "Subscribe to the bot events app_mention, message.channels, message.groups, and message.im.",
  "channels.guide.slack.dm":
    "For direct messages, turn on the Messages Tab under App Home and let people send messages from it.",
  "channels.guide.slack.install":
    "Install the app, copy the bot token, and invite the bot to each channel.",
  "channels.guide.incoming.secret":
    "Copy the signing secret into the service that sends the events.",
  "channels.guide.incoming.add":
    "Add the webhook, then send events to the address on its page.",
  "channels.guide.outgoing.create":
    "Create a webhook in the receiving service and copy its https:// address.",

  "channels.limit.none": "No limit",
  "channels.limit.limited": "Limited",
  "channels.limit.range": "Enter a whole number from 1 to {max}.",
  "channels.limit.messages": "{label}: messages",
  "channels.limit.minutes": "{label}: minutes",
  "channels.limit.every": { one: "message every", other: "messages every" },
  "channels.limit.unit": { one: "minute", other: "minutes" },

  "channels.ids.add": "Add",
  "channels.ids.addOne": "Add {one}",
  "channels.ids.block": "Block",
  "channels.ids.blockOne": "Block {one}",
  "channels.ids.removeOne": "Remove {one} {id}",
  "channels.ids.unblockOne": "Unblock {one} {id}",
  "channels.ids.wrong": "“{id}” is not a {provider} {one} ID.",
  "channels.ids.missing": "Paste a {one} ID.",
  "channels.ids.known": "Already in the list.",
  "channels.ids.full": "Up to {max} entries.",
  "channels.ids.channel": "channel",
  "channels.ids.channel.title": "Channel IDs",
  "channels.ids.channel.example": "Channel ID",
  "channels.ids.user": "user",
  "channels.ids.user.title": "User IDs",
  "channels.ids.user.example": "User ID",
  "channels.ids.role": "role",
  "channels.ids.role.title": "Role IDs",
  "channels.ids.role.example": "Role ID",
  "channels.ids.member": "member",
  "channels.ids.member.title": "Member IDs",

  "channels.preset.replies": "Mentions and replies",
  "channels.preset.mention": "When mentioned",
  "channels.preset.thread": "Mention, then a thread",
  "channels.preset.keywords": "Keywords only",
  "channels.preset.every": "Every message",
  "channels.keyword.tooMany": "Use up to {max} keywords.",
  "channels.keyword.blank":
    "A keyword cannot be empty or start or end with a space.",
  "channels.keyword.control":
    "A keyword cannot contain line breaks or control characters.",
  "channels.keyword.long": "A keyword can be up to {max} bytes long.",
  "channels.keyword.twice": "“{keyword}” is listed twice.",
  "channels.keyword.lookaround":
    "“{keyword}” cannot use lookahead or lookbehind.",
  "channels.keyword.backreference": "“{keyword}” cannot use backreferences.",
  "channels.keyword.everything":
    "“{keyword}” would match every message. Make it need some text.",
  "channels.keyword.invalid": "“{keyword}” is not a valid regular expression.",
  "channels.emoji.slack": "Enter the emoji’s Slack name, such as eyes.",
  "channels.emoji.discord": "Enter one emoji, or name:ID for a custom one.",
  "channels.picks.all": "every channel message",
  "channels.picks.mentions": "mentions",
  "channels.picks.replies": "replies to the bot",
  "channels.picks.keywords": {
    one: "{count} keyword",
    other: "{count} keywords",
  },
  "channels.picks.threads": "every thread message",
  "channels.picks.dm": "direct messages",
  "channels.duration.days": { one: "{count} day", other: "{count} days" },
  "channels.duration.hours": { one: "{count} hour", other: "{count} hours" },
  "channels.duration.minutes": {
    one: "{count} minute",
    other: "{count} minutes",
  },
  "channels.duration.seconds": {
    one: "{count} second",
    other: "{count} seconds",
  },
} as const satisfies Area<"channels">;
