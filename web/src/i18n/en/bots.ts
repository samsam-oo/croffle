import type { Area } from "../messages";

export default {
  "bots.create.title": "New bot",
  "bots.create.name": "Bot name",
  "bots.create.name.missing": "Enter a name.",
  "bots.create.name.long": "Use at most {max} characters.",
  "bots.create.name.characters": "Use letters, digits, and punctuation only.",
  "bots.create.import": "Import a bot",
  "bots.create.import.edit": "Edit import",
  "bots.create.import.remove": "Remove import",
  "bots.create.import.unfinished":
    "Finish or remove this import to create your bot.",
  "bots.create.import.selected": {
    one: "{count} item selected",
    other: "{count} items selected",
  },
  "bots.create.import.use": "Use selection",
  "bots.create.back": "Back to setup",
  "bots.create.cancel": "Cancel",
  "bots.create.submit": "Create bot",
  "bots.create.creating": "Creating…",
  "bots.create.unconfirmed":
    "Could not confirm creation. Check your bots before trying again.",

  "bots.model.account": "AI account",
  "bots.model.default": "Default",
  "bots.model.none": "No AI account is signed in yet.",
  "bots.model.signedOut":
    "{account} is no longer signed in. Choose another account or Default.",
  "bots.model.model": "Model",
  "bots.model.auto": "Auto",
  "bots.model.custom": "Custom…",
  "bots.model.customId": "Custom model ID",
  "bots.model.customId.invalid":
    "Up to 96 letters, digits, . : - and _, starting with a letter or digit.",
  "bots.model.missing":
    "{model} is not available from this account. Choose another model.",
  "bots.model.refresh": "Refresh models",
  "bots.model.loading": "Loading models…",
  "bots.model.unavailable": "Model list unavailable.",

  "bots.source.title": "Source",
  "bots.source.choose": "Choose a source",
  "bots.source.local": "Local",
  "bots.source.node": "Node · {name}",
  "bots.source.refresh": "Refresh nodes",
  "bots.source.finding": "Finding nodes…",
  "bots.source.noNodes":
    "No connected node has Files access. Check Settings → Connections → Nodes.",
  "bots.source.nodesFailed":
    "Could not list nodes. Check your connection and refresh nodes.",
  "bots.source.homeFolder": "Home folder",
  "bots.source.openManusHidden": "OpenManus (hidden install)",

  "bots.detect.title": "Detected bot",
  "bots.detect.choose": "Choose a bot",
  "bots.detect.finding": "Finding bots…",
  "bots.detect.findingLocal": "Finding local bots…",
  "bots.detect.again": "Search again",
  "bots.detect.noneLocal": "No local bots found.",
  "bots.detect.manual": "Can't find your bot?",
  "bots.detect.some": "Search limit reached. Some bots may be missing.",
  "bots.detect.limit": "Search limit reached before any bots were found.",
  "bots.detect.none":
    "No bots found in the node’s home folder. Update and restart older nodes.",
  "bots.detect.failed":
    "Could not search for bots. Check the connection or update the node.",
  "bots.detect.failedLocal":
    "Could not search this computer. Update the desktop app or choose files manually.",

  "bots.load.history": "Include chat history",
  "bots.load.bot": "Load bot",
  "bots.load.bot.loading": "Loading bot…",
  "bots.load.node": "Load from node",
  "bots.load.node.loading": "Loading node files…",
  "bots.load.node.cancel": "Cancel download",
  "bots.load.empty": "No supported files found.",
  "bots.load.emptyBot": "No supported files found for this bot.",
  "bots.load.emptyNoHistory":
    "No supported files found. Try turning on Include chat history.",
  "bots.load.noProfile":
    "No profile files found. Turn on Include chat history.",
  "bots.load.large":
    "This bot is too large. Turn off chat history or choose a smaller export.",
  "bots.load.database":
    "Could not read the Hermes database. Use a consistent SQLite backup.",
  "bots.load.journal":
    "Couldn't read state.db and its journal safely. Close Hermes and retry.",
  "bots.load.expired":
    "The Hermes preview expired. Choose Load from node again.",
  "bots.load.forbidden":
    "Check the node’s Files access or copy the export to a visible folder.",
  "bots.load.unavailable":
    "The node could not load this bot. Check its connection or update it.",
  "bots.load.nodeFailed":
    "Could not read the node files. Check the connection and try again.",
  "bots.load.localFailed":
    "Could not read the local bot. Update the desktop app or choose files manually.",

  "bots.pick.drop": "Drop files or folders here",
  "bots.pick.files": "Choose files",
  "bots.pick.folder": "Choose folder",
  "bots.pick.botFolder": "Choose a bot folder",
  "bots.pick.reading": "Reading files…",
  "bots.pick.failed": "Could not read the selection. Choose other files.",

  "bots.drop.failed": "Could not read that drop. Choose files instead.",
  "bots.drop.tooMany":
    "More than 100,000 files and folders. Drop fewer files or a smaller folder.",
  "bots.drop.unsafeName": "A dropped name isn't safe to import.",
  "bots.drop.unopened": "Couldn't open that drop. Choose files instead.",
  "bots.drop.changed": "A dropped file changed. Drop it again.",
  "bots.drop.nested": "Too many nested folders. Drop a smaller folder.",
  "bots.drop.sameName": "Drop folders with the same name separately.",
  "bots.drop.mixed": "Drop individual files and folders separately.",
  "bots.drop.empty":
    "No supported files found. Drop an agent export or choose files.",

  "bots.import.selected": "{selected} of {total} selected",
  "bots.import.none": "No items found",
  "bots.import.add": "Add more",
  "bots.import.added": "Done adding",
  "bots.import.clear": "Clear selection",
  "bots.import.warnings": { one: "Warning", other: "Warnings" },
  "bots.import.selectAll": "Select all",
  "bots.import.deselectAll": "Deselect all",
  "bots.import.selectAllOf": "Select all {items}",
  "bots.import.deselectAllOf": "Deselect all {items}",
  "bots.import.groupSelected": "{group} selected: {selected} of {total}",
  "bots.import.trust": "I reviewed and trust the selected content",
  "bots.import.profile": "Profile",
  "bots.import.chats": "Chats",
  "bots.import.notes": "Notes",
  "bots.import.skills": "Skills",

  "bots.items.profile": "profile items",
  "bots.items.chats": "chats",
  "bots.items.notes": "notes",
  "bots.items.skills": "skills",
  "bots.items.folders": "bot folders",
  "bots.items.warnings": "warnings",
  "bots.items.messages": "messages",
  "bots.items.messageParts": "message part",
  "bots.items.images": "image",

  "bots.pages.previous": "Previous {items}",
  "bots.pages.next": "Next {items}",
  "bots.pages.range": "{range} {total}",
  "bots.pages.total": "of {total}",

  "bots.select.fixProfile": "Fix or deselect profile item {number}.",
  "bots.select.fixChat": "Fix or deselect chat {number}.",
  "bots.select.fixNote": "Fix or deselect note {number}.",
  "bots.select.fixSkill": "Fix or deselect skill {number}.",
  "bots.select.duplicateSkills": "Rename or deselect duplicate skills.",
  "bots.select.oneSoul": "Select just one personality.",
  "bots.select.oneMemory": "Select just one memory.",
  "bots.select.skills": "Select at most 64 skills.",
  "bots.select.notes": "Select at most 512 notes.",
  "bots.select.chats": "Select at most 512 chats.",
  "bots.select.messages": "Select chats with at most 50,000 messages in total.",
  "bots.select.none": "Select at least one item to import.",

  "bots.review.open": "Review",
  "bots.review.hide": "Hide",
  "bots.review.includeSoul": "Include personality",
  "bots.review.includeMemory": "Include memory",
  "bots.review.includeChat": "Include chat: {title}",
  "bots.review.includeNote": "Include note: {title}",
  "bots.review.includeSkill": "Include skill: {title}",
  "bots.review.soul": "Personality",
  "bots.review.memory": "Memory",
  "bots.review.chatTitle": "Chat title",
  "bots.review.noteTitle": "Note title",
  "bots.review.note": "Note content",
  "bots.review.skillTitle": "Skill title",
  "bots.review.skillSummary": "Skill summary",
  "bots.review.skill": "Skill content",
  "bots.review.messageCount": {
    one: "{count} message",
    other: "{count} messages",
  },
  "bots.review.messages": "Messages",
  "bots.review.user": "User",
  "bots.review.assistant": "Assistant",
  "bots.review.undated": "Date unknown",
  "bots.review.image": "Image {number} of {total}",
  "bots.review.skillOff":
    "This skill will be off. Shorten it to {size} bytes or less.",
  "bots.review.problem.chatTitle":
    "Use a one-line chat title of 1 to 80 characters.",
  "bots.review.problem.chatLong":
    "This chat exceeds 50,000 messages. Deselect it to continue.",
  "bots.review.problem.noteTitle":
    "Use a one-line note title of 1 to 180 characters.",
  "bots.review.problem.skillTitle":
    "Use a one-line skill title of 1 to 180 characters.",
  "bots.review.problem.noSummary": "Enter a skill summary.",
  "bots.review.problem.summaryLong":
    "Shorten the skill summary to 512 bytes or less.",
  "bots.review.problem.empty": "Enter some text or deselect this item.",
  "bots.review.problem.long":
    "Shorten the text to {size} bytes or less, or deselect this item.",

  "bots.warning.tooMany":
    "More than 100,000 files. Choose individual files or a smaller folder.",
  "bots.warning.documentLimit":
    "Skipped files beyond the 512 document / 8 MiB preview limit. Choose fewer files.",
  "bots.warning.noteLimit":
    "Skipped files beyond the 512 daily note / 32 MiB preview limit. Choose fewer files.",
  "bots.warning.historyLimit":
    "Skipped files beyond the 512 history file / 64 MiB preview limit. Choose fewer files.",
  "bots.warning.databaseLimit":
    "Skipped files beyond the one state.db / 64 MiB preview limit. Load larger databases from a node or the desktop app.",
  "bots.warning.largeHistories": "Skipped history files over 10 MiB: {count}.",
  "bots.warning.largeDocuments": "Skipped documents over 128 KiB: {count}.",
  "bots.warning.noMatch":
    "No matching files. Choose an agent folder, SOUL.md, MEMORY.md, SKILL.md, state.db or a JSON chat.",
  "bots.warning.otherFiles": {
    one: "Skipped {count} other file.",
    other: "Skipped {count} other files.",
  },
  "bots.warning.chatLimit":
    "Skipped chats beyond the limit of 1,024 chats or 100,000 messages. Choose fewer files.",
  "bots.warning.emptySoul": "skipped empty soul.",
  "bots.warning.emptyIdentity": "skipped empty identity.",
  "bots.warning.emptyMemory": "skipped empty memory.",
  "bots.warning.emptyNote": "skipped empty note.",
  "bots.warning.emptySkill": "skipped empty skill.",
  "bots.warning.journal":
    "skipped because of {file}. Use a consistent SQLite backup.",
  "bots.warning.noJournal":
    "may be missing recent messages. Use a consistent SQLite backup.",
  "bots.warning.notText": "could not read as UTF-8 text.",
  "bots.warning.binary": "skipped binary data.",
  "bots.warning.frontMatter": "invalid or unsupported skill front matter.",
  "bots.warning.prompts":
    "expected only literal SYSTEM_PROMPT or NEXT_STEP_PROMPT assignments.",
  "bots.warning.duplicateSkill":
    "Duplicate skill title. Rename one or select only one.",
  "bots.warning.duplicateSoul": "Duplicate SOUL. Select only one.",
  "bots.warning.duplicateMemory": "Duplicate MEMORY. Select only one.",
  "bots.warning.otherAgent":
    "Check the OpenClaw agent in each chat's source path.",

  "bots.chat.skipped": "Skipped hidden, system, tool or unsupported records.",
  "bots.chat.media":
    "Skipped unsupported or invalid media. Only inline PNG and JPEG images are supported.",
  "bots.chat.imageLimit":
    "Skipped images over the limit of 6 per message, 4 MiB each and 8 MiB combined.",
  "bots.chat.blocks":
    "Skipped unsupported non-text blocks, tools or reasoning.",
  "bots.chat.content": "Skipped invalid message content.",
  "bots.chat.emptyMessages": "Skipped empty or invalid messages.",
  "bots.chat.longMessages": "Skipped messages with more than 1 MiB of text.",
  "bots.chat.dates": "Skipped invalid dates.",
  "bots.chat.shortened": "Some messages were already shortened in this export.",
  "bots.chat.tooLarge": "skipped history over 10 MiB.",
  "bots.chat.messageRecords": "Skipped invalid message records.",
  "bots.chat.replaced": "Skipped replaced message versions.",
  "bots.chat.historyRecords": "Skipped invalid history records.",
  "bots.chat.sessionIds": "Skipped records with invalid session IDs.",
  "bots.chat.json": "Skipped malformed JSON records.",
  "bots.chat.recordLimit":
    "skipped history over 100,000 records. Choose a smaller export.",
  "bots.chat.emptySessions": "Skipped sessions with no readable messages.",
  "bots.chat.none": "No supported chat messages found.",

  "bots.hermes.large":
    "Skipped database over 64 MiB. Load larger databases from a node or the desktop app.",
  "bots.hermes.slow":
    "Reading the database took too long. Export fewer chats instead.",
  "bots.hermes.reader": "Could not open the Hermes history reader.",
  "bots.hermes.partial":
    "Not all Hermes chats are included in this preview. Export missing chats separately.",
  "bots.hermes.largeMessages":
    "Skipped message data over 12 MiB including media. Export the chat separately.",
  "bots.hermes.hiddenMessages":
    "Skipped hidden, superseded, system, tool or non-text messages.",
  "bots.hermes.position":
    "Skipped messages without a valid session or position.",
  "bots.hermes.chatLimit":
    "Only the 512 most recently written chats are shown.",
  "bots.hermes.malformed": "Skipped malformed Hermes message data.",
  "bots.hermes.undated": "Messages with missing or invalid dates are undated.",
  "bots.hermes.messageLimit":
    "More than 50,000 messages. Export fewer chats instead.",
  "bots.hermes.sessions": "Skipped hidden, tool or missing sessions.",
  "bots.hermes.none": "No readable Hermes chats found.",
  "bots.hermes.checkpoint":
    "Only checkpointed data is shown. If recent messages are missing, use a consistent SQLite backup.",
  "bots.hermes.unreadable":
    "Could not read this Hermes database. Use a consistent SQLite backup.",

  "bots.look.crescent": "Croissant",
  "bots.look.waffle": "Waffle",
  "bots.look.triangle": "Triangle",
  "bots.look.twist": "Twist",
  "bots.look.round": "Round",
  "bots.look.heart": "Heart",
  "bots.look.bite": "Bitten waffle",
  "bots.look.caramel": "Caramel",
  "bots.look.berry": "Berry",
  "bots.look.sky": "Sky",
  "bots.look.mint": "Mint",
  "bots.look.lemon": "Lemon",
  "bots.look.violet": "Violet",
  "bots.look.coral": "Coral",
  "bots.look.graphite": "Graphite",
  "bots.look.round-glasses": "Round glasses",
  "bots.look.square-glasses": "Square glasses",
  "bots.look.sunglasses": "Sunglasses",
  "bots.look.heart-glasses": "Heart glasses",
  "bots.look.eyepatch": "Eyepatch",
  "bots.look.chef-hat": "Chef hat",
  "bots.look.beret": "Beret",
  "bots.look.beanie": "Beanie",
  "bots.look.cap": "Cap",
  "bots.look.crown": "Crown",
  "bots.look.headphones": "Headphones",
  "bots.look.graduation-cap": "Graduation cap",
  "bots.look.party-hat": "Party hat",
  "bots.look.ribbon": "Ribbon",
  "bots.look.flower": "Flower",
  "bots.look.bow-tie": "Bow tie",
  "bots.look.necktie": "Necktie",
  "bots.look.scarf": "Scarf",
  "bots.look.relaxed": "Relaxed",
  "bots.look.lively": "Lively",
  "bots.look.meticulous": "Meticulous",
  "bots.look.shy": "Shy",
  "bots.look.cool": "Cool",
  "bots.look.quirky": "Quirky",
  "bots.hidden.description":
    "Review app and bot conversations that continue outside the chat list.",
  "bots.hidden.search": "Search titles, bots and messages",
  "bots.hidden.count": {
    one: "{count} hidden chat",
    other: "{count} hidden chats",
  },
  "bots.hidden.noMatches": "No hidden chats match your search.",
  "bots.hidden.explanation":
    "Hidden chats keep working and remain searchable. Approvals, questions, failures and reminders still appear in the Inbox. Sending a message brings the chat back to the list.",
  "bots.settings.description":
    "Manage how this bot talks, connects and asks for permission.",
  "bots.settings.workspace": "My bot · Private workspace",
} as const satisfies Area<"bots">;
