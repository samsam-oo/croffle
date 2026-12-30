import type { Area } from "../messages";

export default {
  "composer.attach.drop": "Drop to attach",
  "composer.attach.files": "Attach files",
  "composer.attach.image": "Image {number}",
  "composer.attach.images": "Attach images",
  "composer.attach.list": "Attachments to send",
  "composer.attach.preview": "Preview image {number}",
  "composer.attach.reading": "Reading attachments…",
  "composer.attach.readingFile": "Reading…",
  "composer.attach.refused":
    "Not sent. The engine refused an attachment. Remove it and try again.",
  "composer.attach.remove": "Remove {name}",
  "composer.attach.removeImage": "Remove image {number}",
  "composer.attach.sending": "Sending attachments…",
  "composer.attach.toSend": "The image to send with this message",
  "composer.attach.toSendMany": "The images to send with this message",
  "composer.attach.tooMany":
    "A message can hold up to 6 images and files, the images 8 MiB in total.",
  "composer.command.compact": "Compact chat context",
  "composer.command.computer": "Control the computer",
  "composer.command.context": "Show context usage",
  "composer.command.list": "Commands",
  "composer.command.read": "Read a file",
  "composer.command.run": "Run a shell command",
  "composer.command.write": "Write a file",
  "composer.field": "Message",
  "composer.fieldFor": "Message {name}",
  "composer.file.empty": "This file is empty.",
  "composer.file.excelSlow":
    "This Excel file takes too long to read. Save part of it as CSV.",
  "composer.file.imageNotOpened":
    "This image can't be opened here. Save it as JPEG or PNG and attach that.",
  "composer.file.imageTooLarge":
    "This image is too large to open here. Attach a smaller one.",
  "composer.file.notRead": "This file could not be read. Try again.",
  "composer.file.notUtf8":
    "This text is not in UTF-8. Save it as UTF-8 and try again.",
  "composer.file.oldOffice":
    "Old or password-protected Office files can't be read. Save it as .xlsx or PDF without a password.",
  "composer.file.onlyImages": "Only images can be attached to this engine.",
  "composer.file.pdfDamaged":
    "This PDF could not be read. Attach a screenshot instead.",
  "composer.file.pdfLocked":
    "This PDF has a password. Attach a copy without one, or a screenshot.",
  "composer.file.pdfNoText":
    "This PDF has no text, as a scan. Attach a screenshot of the page instead.",
  "composer.file.pdfNotLoaded":
    "Could not load what reads PDF files. Check the connection and try again.",
  "composer.file.pdfSlow":
    "This PDF takes too long to read. Attach a smaller one, or a screenshot.",
  "composer.file.tooLarge":
    "A text or CSV file can be up to 1 MiB, an Excel or PDF file up to 10 MiB.",
  "composer.file.unsupported":
    "Only images, text, CSV, Excel (.xlsx), and PDF files can be attached. Save others as PDF.",
  "composer.format": "Formatting",
  "composer.format.bold": "Bold",
  "composer.format.code": "Inline code",
  "composer.format.italic": "Italic",
  "composer.format.quote": "Quote",
  "composer.format.strikethrough": "Strikethrough",
  "composer.hint.commandAttached":
    "A command takes no attachments. Remove them or the command.",
  "composer.hint.commandShared":
    "A command goes to one participant. Mention only one.",
  "composer.hint.connecting": "Connecting to the engine…",
  "composer.hint.keys": "Enter to send, Shift+Enter for a new line.",
  "composer.hint.noFiles": "This engine takes no files. Remove them to send.",
  "composer.hint.noImages": "This engine takes no images. Remove them to send.",
  "composer.hint.nul": "Remove the NUL character (U+0000) to send.",
  "composer.hint.offline": "Offline. You can send once the engine reconnects.",
  "composer.hint.tab": "Tab for the next bot, Escape then Tab to leave.",
  "composer.hint.tooLong": "Too long: {bytes} of {max} bytes.",
  "composer.hint.unknownMention":
    "Start with @ and a bot's name, or @all to send.",
  "composer.hint.unpaired": "Pair this device to send messages.",
  "composer.mention": "Mention a participant",
  "composer.mention.bots": "Bots",
  "composer.mention.everyone": "Everyone (@all)",
  "composer.mention.guests": "Other bots · can read this chat",
  "composer.mention.references": "Other bots · reference only",
  "composer.mention.lead": "{name} (lead)",
  "composer.mention.none": "No matching participants",
  "composer.mention.participants": "Participants",
  "composer.new": "New chat",
  "composer.new.addPeople": "Add people",
  "composer.new.log": "New conversation",
  "composer.new.nextBot": "Tab while writing: next bot",
  "composer.new.openProfile": "Open profile for {name}",
  "composer.new.profile": "Profile",
  "composer.new.refused":
    "Not sent. The engine refused this chat. Check who it is to.",
  "composer.new.starting": "Starting the chat…",
  "composer.new.to": "To",
  "composer.new.toNames": "To {names}",
  "composer.recipients": "Recipients",
  "composer.recipients.botOf": "bot of {owner}",
  "composer.recipients.cancel": "Cancel",
  "composer.recipients.clearSearch": "Clear search",
  "composer.recipients.count":
    "{people}/{maxPeople} people · {bots}/{maxBots} bots",
  "composer.recipients.friends": "Friends",
  "composer.recipients.gone":
    "A recipient is no longer available. Remove them to continue.",
  "composer.recipients.lead": "Lead",
  "composer.recipients.myBots": "My bots",
  "composer.recipients.noMatch": "No matching friends or bots",
  "composer.recipients.none": "No friends or bots yet",
  "composer.recipients.openExisting": "Open existing chat",
  "composer.recipients.removesBots": "Removes their bots too",
  "composer.recipients.search": "Search",
  "composer.recipients.searchAll": "Search all",
  "composer.recipients.searchLabel": "Search friends and bots",
  "composer.recipients.selected": "Selected",
  "composer.recipients.sharedBots": "Shared bots",
  "composer.recipients.tooManyBots":
    "Choose up to {max} bots for a chat with friends.",
  // Read in a row, the first and last for screen readers only.
  "composer.recipients.unavailable": "Unavailable",
  "composer.recipients.unavailable.after": "from recipients",
  "composer.recipients.unavailable.before": "Remove",
  "composer.recipients.write": "Write message",
  "composer.send": "Send message",
  "composer.send.failed": "Not sent. Check the connection and try again.",
  "composer.send.limited":
    "Not sent. Too many requests. Wait a moment and try again.",
  "composer.shared.botGone":
    "A bot is no longer available. Remove it to continue.",
  "composer.shared.failed": "Couldn’t start the chat.",
  "composer.shared.name": "Group name (optional)",
  "composer.shared.nameTooLong": "Use at most 120 bytes for the group name.",
  "composer.shared.start": "Start new chat",
  "composer.stop": "Stop the reply",
  "composer.stop.all": "Stop all replies",
  "composer.unknownBot": "Unknown bot",
} as const satisfies Area<"composer">;
