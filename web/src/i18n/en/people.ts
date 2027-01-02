import type { Area } from "../messages";

export default {
  "people.message": "Message",
  "people.accept": "Accept",
  "people.decline": "Decline",
  "people.cancelRequest": "Cancel request",
  "people.removeFriend": "Remove friend",
  "people.block": "Block",
  "people.unblock": "Unblock",
  "people.blockTitle": "Block {name}?",
  "people.removeTitle": "Remove {name} as a friend?",
  "people.endingNote": "Bot sharing ends and shared chats close.",
  "people.cancel": "Cancel",

  "people.friends": "Friends",
  "people.friends.back": "Back to Friends",
  "people.friends.clearSearch": "Clear search",
  "people.friends.loading": "Loading Friends…",
  "people.friends.noMatch": "No matching friends",
  "people.friends.none": "No friends yet",
  "people.friends.offline": "Offline. Reconnect to update Friends.",
  "people.friends.pending": "{count} pending",
  "people.friends.pendingLabel": "Friends, {count} pending",
  "people.friends.search": "Search friends",
  "people.friends.stale":
    "Could not refresh Friends. Details may be out of date.",
  "people.members.offline": "Offline. Reconnect to update Members.",
  "people.members.stale":
    "Could not refresh Members. Details may be out of date.",
  "people.refresh": "Refresh",

  "people.contact": "Contact",
  "people.contact.gone": "This contact is no longer available.",
  "people.contact.more": "More actions",
  "people.blocked": "Blocked",
  "people.blocked.none": "Nobody is blocked.",
  "people.requests": "Friend requests",
  "people.requests.from": "Request from {person}",
  "people.requests.queued": "Request queued for {address}",
  "people.requests.sent": "Sent requests",
  "people.requests.sentNone": "No pending requests.",

  "people.add": "Add friend",
  "people.add.hint":
    "Enter a username, name@example.com or a complete friend link.",
  "people.add.offline": "Reconnect to send a friend request.",
  "people.add.placeholder": "Username or name@example.com",
  "people.add.send": "Send request",

  "people.address.copy": "Copy address",
  "people.address.copyFailed": "Automatic copy failed. Copy the selected text.",
  "people.address.copyFriendLink": "Copy friend link",
  "people.address.copyLink": "Copy link",
  "people.address.copyManually": "Copy manually",
  "people.address.failed": "Couldn’t load your friend address.",
  "people.address.linkOf": "Friend link for {address}",
  "people.address.qr": "My QR code",
  "people.address.share": "Share link",
  "people.address.shareFailed":
    "Could not share. Copy the friend link instead.",
  "people.address.shareTitle": "Add a friend on Croffle",

  "people.profile": "My profile",
  "people.profile.edit": "Edit profile",
  "people.profile.changed":
    "Your profile changed elsewhere. Copy your edits before reloading.",
  "people.profile.name": "Display name",
  "people.profile.nameTooLong": "Use at most 80 bytes for the display name.",
  "people.profile.photo": "Profile photo",
  "people.profile.photo.add": "Add photo",
  "people.profile.photo.change": "Change photo",
  "people.profile.photo.invalid": "Choose a JPEG, PNG or WebP up to 16 MB.",
  "people.profile.photo.remove": "Remove photo",
  "people.profile.reload": "Reload profile",
  "people.profile.save": "Save profile",
  "people.profile.status": "Status",
  "people.profile.statusTooLong": "Use at most 280 bytes for your status.",
  "people.profile.username": "Username",
  "people.profile.username.hint": "3–32 letters (a–z), digits or underscores",
  "people.profile.username.placeholder": "@username",

  "people.pair": "Pair another device",
  "people.pair.private": "Private QR code and link",
  "people.pair.hint": "Sign in to your account on another device.",
  "people.pair.copy": "Copy link",
  "people.pair.copyFailed": "Automatic copy failed. Copy the selected link.",
  "people.pair.done": "Done",
  "people.pair.expired": "Link expired.",
  "people.pair.for": "Pair another device for @{username}",
  "people.pair.invitation": "Invitation link",
  "people.pair.link": "Pairing link",
  "people.pair.qr": "Device pairing QR code",
  "people.pair.scan": "In Croffle on your other device, choose {button}.",
  "people.pair.scan.button": "Scan QR code",
  "people.invite": "Invite member",
  "people.invite.hint": "Share a link to join this server.",
  "people.link.expiry": "Expires",
  "people.link.expiry.5m": "5 minutes",
  "people.link.expiry.1h": "1 hour",
  "people.link.expiry.1d": "1 day",
  "people.link.expiry.7d": "7 days",
  "people.link.expiry.never": "No expiry",
  "people.link.expiry.date": "Custom",
  "people.link.date": "Expiry date",
  "people.link.date.invalid": "Choose a day within the next year.",
  "people.link.once": "One use",
  "people.link.reusable": "Reusable",
  "people.link.expires.minutes": "Expires in 5 minutes",
  "people.link.expires.at": "Expires {time}",
  "people.link.once.minutes": "Works once, within 5 minutes of making it.",
  "people.link.many.minutes":
    "Works any number of times within 5 minutes of making it.",
  "people.link.once.until": "Works once, until {time}.",
  "people.link.many.until": "Works any number of times until {time}.",
  "people.link.once.never.device":
    "Stays open until someone uses it. Whoever has the link can sign in to your account.",
  "people.link.once.never.invite":
    "Stays open until someone uses it. Whoever has the link can create an account on this server.",
  "people.link.many.never": "Works any number of times until you cancel it.",
  "people.link.create": "Create link",
  "people.link.creating": "Creating link…",
  "people.link.failed": "Could not create the link. Try again.",
  "people.link.tooMany":
    "Too many links are still usable. Cancel some you don’t need.",
  "people.link.tooManyPermanent":
    "Up to 5 pairing links can have no expiry. Cancel one you don’t need.",
  "people.switch": "Change account",
  "people.switch.consent": "Replace the pairing for @{username} on this device",
  "people.switch.link": "Other account’s pairing link or token",

  "people.role.admin": "Admin",
  "people.role.member": "Member",
  "people.role.owner": "Owner",
  "people.access.makeAdmin": "Make admin",
  "people.access.makeMember": "Make member",
  "people.access.restore": "Restore access",
  "people.access.suspend": "Suspend account",
  "people.access.suspended": "Suspended",
  "people.access.transfer": "Transfer ownership",
  "people.access.transferNote": "Only the new owner can transfer it back.",

  "people.share": "Share bots",
  "people.share.bots": "Bots to share",
  "people.share.by": "Bots shared by {person}",
  "people.share.changed": "Your selection changed. Cancel and choose again.",
  "people.share.confirm": "Share",
  "people.share.count": "{count}/{limit} selected",
  "people.share.mine": "My bots",
  "people.share.noMatch": "No matching bots",
  "people.share.none": "No bots available",
  "people.share.search": "Search bots",
  "people.share.selected": "Selected bots",
  "people.share.title": "Share bots with {person}",
  "people.share.with": "Bots you share with {person}",
  "people.unshare": "Stop sharing",
  "people.unshare.note": "Chats that use this bot will close.",
  "people.unshare.of": "Stop sharing {bot}",
  "people.unshare.title": "Stop sharing {bot} with {person}?",

  "people.ask.as": "Ask as",
  "people.ask.as.gone": "Unavailable",
  "people.ask.as.goneNote":
    "Your bot is no longer available. Choose who should ask.",
  "people.ask.as.myself": "Myself",
  "people.ask.bot": "Ask {name}",
  "people.ask.changed": "The available bots changed. Cancel and choose again.",
  "people.ask.private": "Private · {person}’s AI",
  "people.ask.several": "Ask multiple bots",
  "people.ask.shared": "Shared chat",
  "people.ask.start": "Start chat",
  "people.ask.startWith": "Start chat with {count} bots",

  "people.brief": "Private brief",
  "people.brief.asking": "Asking…",
  "people.brief.cancel": "Cancel private brief",
  "people.brief.confirm": "Confirm and ask",
  "people.brief.edit": "Edit brief",
  "people.brief.hint": "Enter to review, Shift+Enter for a new line.",
  "people.brief.review": "Review",
  "people.brief.reviewing": "Review private brief",
  "people.brief.route": "Private · {from} → {to}",
  "people.brief.willAsk": "{from} will ask {to}.",
  "people.tooLong": "Shorten this to 4,096 bytes or less.",

  "people.you": "You",
  "people.speaker.bot": "{tag} {bot} · {owner}",
  "people.speaker.ownBot": "{tag} {bot} · {owner} (yours)",
  "people.speaker.tag": "Bot",
  "people.speaker.unknownBot": "Unknown bot",
  "people.speaker.you": "{name} (you)",
  "people.audience.everyone": "Visible to everyone:",
  "people.audience.only": "Reply visible only to {name}.",
  "people.audience.replyTo": "Reply to {name}.",
  "people.audience.withBot": "+ bot {bot}",

  "people.post.asked": "{who} asked:",
  "people.post.mention": "Mention {name}",
  "people.post.to": "To {names}",
  "people.offer.cancel": "No, cancel",
  "people.offer.confirm": "Yes, ask",
  "people.offer.direct": "Ask {who}? This shares your name and this question.",
  "people.offer.room": "Ask {who} privately? Everyone will see the reply.",
  "people.waiting.decision": "Waiting for {who} to decide",
  "people.waiting.reply": "Waiting for {who} to reply",

  "people.field.allBots": "All bots (@all)",
  "people.field.askThrough": "Ask through {name}",
  "people.field.askWho": "Ask @{name}",
  "people.field.asking": "Asking {bots}",
  "people.field.askingVisible": "Asking {bots} · Visible to everyone",
  "people.field.chooseBot": "Choose a bot.",
  "people.field.chooseBotOrAll": "Choose a bot or use @all.",
  "people.field.hint": "Enter to send, Shift+Enter for a new line.",
  "people.field.oneBot": "Mention only one bot in this chat.",
  "people.field.toAllBots": "Message all {count} bots",
  "people.field.toEveryone": "Message everyone",
  "people.field.toOne": "Message {name}",

  "people.field.friendsBot":
    "Your friend may learn what this is about when their bot works on it.",

  "people.answering": "{bot} is answering…",
  "people.typing": {
    one: "{names} is typing…",
    other: "{names} are typing…",
  },
  "people.typing.several": "Several people are typing…",
  "people.withheld": "Hidden, because it looks like it has a password or key.",

  "people.line.joined": "{names} joined",
  "people.line.joined.you": "You joined",
  "people.line.left": "{names} left",
  "people.line.left.you": "You left",
  "people.line.renamed": "{who} named the chat {name}",
  "people.line.renamed.you": "You named the chat {name}",

  "people.read.open": "Read by",
  "people.read.read": "Read",
  "people.read.title": "Who has read this",
  "people.read.unread": "Not read yet",
  "people.read.untold":
    "Not known for {names}. Their server has an older version of Croffle.",
  "people.read.waiting": {
    one: "{count} person hasn’t read this",
    other: "{count} people haven’t read this",
  },

  "people.notSent.why":
    "Someone joined or left while this was on its way. Send it again to the people who are here now.",

  "people.older":
    "Some features aren’t available here yet. The Croffle server of {names} needs an update.",
  "people.rename.older":
    "This chat can’t be renamed yet. The Croffle server of {names} needs an update first.",
  "people.rename.unavailable": "This chat can’t be renamed right now.",
  "people.files.older":
    "Images and files can’t be sent here yet. The Croffle server of {names} needs an update first.",
  "people.edit": "Edit",
  "people.edit.hint":
    "Enter to save, Shift+Enter for a new line, Escape to cancel.",
  "people.edit.hint.return": "Enter for a new line. The Save button saves.",
  "people.edit.older":
    "Messages can’t be edited, deleted or reacted to here yet. The Croffle server of {names} needs an update first.",
  "people.edit.save": "Save",
  "people.edit.unavailable":
    "Messages can’t be edited, deleted or reacted to in this chat right now.",
  "people.edited": "edited",
  "people.delete": "Delete",
  "people.delete.confirm": "Delete",
  "people.delete.copies": "Copies on other servers and in backups may remain.",
  "people.delete.everyone": "Deleted for everyone in this chat.",
  "people.delete.title": "Delete this message?",
  "people.react.older":
    "Other emoji work once everyone’s Croffle server here is updated.",
  "people.react.who": "Who reacted",
  "people.change.deleting": "Deleting…",
  "people.change.discard": "Leave it as it is",
  "people.change.notDeleted":
    "Not deleted yet, because someone joined or left.",
  "people.change.notEdited": "Edit not sent, because someone joined or left.",
  "people.change.saving": "Sending your edit…",
  "people.files.unavailable":
    "Images and files can’t be sent in this chat right now.",

  "people.review": "Private requests",
  "people.review.allow": "Allow once",
  "people.review.askedIn": "{who} asked in {room}",
  "people.review.botReply": "Bot reply",
  "people.review.botReplyAll": "Bot reply to everyone",
  "people.review.count": "Private requests ({count})",
  "people.review.direct": "Answer directly",
  "people.review.none": "No private questions waiting.",
  "people.review.of": "Private request · {title}",
  "people.review.question": "{bot} · How should I answer?",
  "people.review.saved": "Decision saved.",
  "people.review.sendMine": "Send as myself",
  "people.review.shared": "{who} shared this question for review.",
  "people.review.toBotReply": "Back to bot reply",
  "people.review.yourReply": "Your reply",
  "people.review.yourReplyAll": "Your reply to everyone",

  "people.chat": "Chat",
  "people.chat.bots": { one: "{count} bot", other: "{count} bots" },
  "people.chat.close": "Close chat",
  "people.chat.closed": "Conversation closed.",
  "people.chat.details": "Chat details",
  "people.chat.empty": "No messages yet",
  "people.chat.inviting": "Inviting",
  "people.chat.leave": "Leave chat",
  "people.chat.loading": "Loading chat…",
  "people.chat.log": "Direct messages",
  "people.chat.offline": "Offline. Reconnect to update chats.",
  "people.chat.people": { one: "{count} person", other: "{count} people" },
  "people.chat.previewBot": "{name} (bot)",
  "people.chat.stale": "Could not refresh chats. Details may be out of date.",
  "people.chat.unavailable": "This chat is not available.",

  "people.roster.botOf": "Bot · {owner}",
  "people.roster.botOwner": "Bot owner: {name}",
  "people.roster.bots": "Bots in this chat",
  "people.roster.host": "Host",
  "people.roster.left": "Left the chat: {names}",
  "people.roster.members": "Members",
  "people.roster.membersCount": "Members ({count})",
  "people.roster.seats": "{count} of {limit} people",
  "people.roster.youHost": "You · Host",

  "people.expand": "Add people or bots",
  "people.expand.add": "Add",
  "people.expand.addBots": "Add bots",
  "people.expand.bots": "{count} of {limit} bots",
  "people.expand.changed":
    "Members or bot access changed. Reload your choices.",
  "people.expand.failed": "Couldn’t load members and bots.",
  "people.expand.history": "New members can see the full chat history.",
  "people.expand.loading": "Loading members and bots…",
  "people.expand.left": "Left this chat before",
  "people.expand.none": "No other friends or bots are available.",
  "people.expand.older":
    "These people can’t be added yet. The Croffle server of {names} needs an update first.",
  "people.expand.private": "Private chat",
  "people.expand.reload": "Reload choices",
  "people.expand.separate": "Separate group with {bots}",
  "people.expand.start": "Start new chat",

  "people.room.alone":
    "Nobody can join this room any more. Close it and start a chat with friends instead.",
  "people.room.closeAll": "Close for everyone",
  "people.room.closed": "Room closed.",
  "people.room.leave": "Leave room",
  "people.room.log": "Room messages",
  "people.room.start": "Start room",
  "people.room.waiting": "Waiting for the host to start.",

  "people.problem.changedOften":
    "You changed this message too often. Write a new one instead.",
  "people.problem.addressUnreachable":
    "Could not send the request. Check the address or your server’s federation.",
  "people.problem.alreadyConnected":
    "You already have a connection or a pending request.",
  "people.problem.changed":
    "This changed on another device. Refresh and try again.",
  "people.problem.chatChanged":
    "The chat changed or already exists. Refresh and check your chats.",
  "people.problem.chatLimit":
    "Chat limit reached. One of you must close a chat first.",
  "people.problem.directDenied":
    "No access to this 1:1 chat. Refresh and try again.",
  "people.problem.directUnsupported":
    "The engine didn’t accept this 1:1 chat. Ask its operator to update it.",
  "people.problem.directUnverified":
    "Could not verify this 1:1 chat. Refresh before trying again.",
  "people.problem.limited": "Limit reached. Wait a moment before trying again.",
  "people.problem.memberSetup":
    "Can’t create member workspaces. Ask the server operator to check database permissions.",
  "people.problem.notShared":
    "Everyone must be friends, with each bot shared with everyone.",
  "people.problem.filesOldServer":
    "Not sent. Someone’s Croffle server needs an update before it takes images and files.",
  "people.problem.oldServer":
    "Someone’s Croffle server needs an update before this works.",
  "people.problem.privateDenied":
    "No access to this private chat. Refresh and try again.",
  "people.problem.privateUnsupported":
    "The engine didn’t accept this private chat. Ask its operator to update it.",
  "people.problem.privateUnverified":
    "Could not verify this private chat. Refresh before trying again.",
  "people.problem.refused":
    "The engine refused this change. Check the details and your permissions.",
  "people.problem.roomChanged":
    "This changed on another device. Review the latest version and try again.",
  "people.problem.roomFull":
    "Chat limit reached. Start a new chat to keep talking.",
  "people.problem.roomLimited": "Limit reached. Check the room and try again.",
  "people.problem.roomRefused":
    "The engine refused this. Remove any keys or secrets from your text.",
  "people.problem.roomUnconfirmed":
    "Could not confirm this change. Check the room before trying again.",
  "people.problem.unconfirmed":
    "Could not confirm this change. Refresh before trying again.",
  "people.problem.usernameTaken":
    "That username is unavailable. Try another one.",
  "people.problem.usernameUnknown":
    "Could not send the request. Check the username.",
} as const satisfies Area<"people">;
