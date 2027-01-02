import type { Area } from "../messages";

export default {
  "skills.skill": "Skill",
  "skills.readOnly": "Skill · Read only",
  "skills.allBots": "All bots",
  "skills.selectedBots": "Selected bots",
  "skills.ownerRemoved": "Original bot removed",
  "skills.search": "Search skill titles, content and bots",
  "skills.search.empty": "No matching skills.",
  "skills.empty": "No skills yet.",
  "skills.enabled": "Enabled",
  "skills.disabled": "Disabled",
  "skills.switch": "Enabled",
  "skills.switch.hint": "Bots do not use this skill while it is off.",
  "skills.usedBy.one": "You can share it with other bots.",
  "skills.usedBy.selected": "Shared bots use it too.",
  "skills.usedBy.all": "Also bots that are made later.",
  "skills.share": "Share",
  "skills.share.question": "Which bots should use it?",
  "skills.share.question.many": {
    one: "Which bots should use {count} skill?",
    other: "Which bots should use {count} skills?",
  },
  "skills.share.owner": "Its original bot can always use it.",
  "skills.share.orphan":
    "Its original bot was deleted, so choose at least one.",
  "skills.share.many":
    "Replaces who uses them now. The original bot of each can always use it.",
  "skills.share.links":
    "Sharing removes links to memory documents. They do not come back when you stop sharing.",
  "skills.share.ownerOnly": "Original bot only",
  "skills.share.ownerOnly.hint": "Stops sharing.",
  "skills.share.maker": "Original bot",
  "skills.share.all": "Share with all bots",
  "skills.share.bots": {
    one: "Share with {count} bot",
    other: "Share with {count} bots",
  },
  "skills.share.stop": "Stop sharing",
  "skills.unsaved": "Unsaved changes",
  "skills.revert": "Undo changes",
  "skills.saved": "Skill saved.",
  "skills.versions": "Earlier versions",
  "skills.versions.changed": "Last changed on {day}.",
  "skills.versions.count": { one: "{count}", other: "{count}" },
  "skills.enable": "Enable {title}",
  "skills.overridden": "This bot’s own skill of this name is used instead.",
  "skills.tooLong":
    "Too long to enable or share. Shorten the steps to {size} bytes, and when to use it to 512.",
  "skills.incomplete":
    "Before it can be enabled or shared, it needs both when to use it and the steps.",
  "skills.offline": "Connect to the engine to change skills.",

  "skills.new": "New skill",
  "skills.edit.action": "Edit",
  "skills.title": "Title",
  "skills.title.missing": "Enter a title.",
  "skills.title.long": "Shorten the title to {max} characters or less.",
  "skills.summary": "When to use it",
  "skills.summary.hint":
    "Bots see only this and the title until they need the skill.",
  "skills.summary.missing": "Write when to use it.",
  "skills.content": "Steps",
  "skills.content.missing": "Write the steps.",
  "skills.shorten": "Shorten this to {size} bytes or less.",
  "skills.enableOnSave": "Enable when saved",
  "skills.create": "Create skill",
  "skills.creating": "Creating…",
  "skills.save": "Save",
  "skills.saving": "Saving…",
  "skills.form.taken":
    "Another skill already has this title. Choose another one. What you typed is still here.",
  "skills.form.changed":
    "The skill was changed elsewhere. What you typed is still here: check it, then save again.",

  "skills.bot": "Bot",
  "skills.delete": "Delete",
  "skills.delete.question": "Delete this skill?",
  "skills.delete.one": "Its bot can no longer use it.",
  "skills.delete.all": "It is deleted for every bot.",
  "skills.delete.confirm": "Delete skill",

  "skills.problem.changed":
    "The skill was changed elsewhere. Check it before you try again.",
  "skills.problem.name":
    "Another shared skill already has this title. Rename one of them first.",
  "skills.problem.botName":
    "The original bot already has its own skill of this title. Rename one of them first.",
  "skills.problem.access":
    "This device no longer has access. Check your connection to the engine.",
  "skills.problem.refused":
    "The engine did not accept this. The skill may be gone, or its text may not be allowed.",
  "skills.problem.unsupported":
    "This engine cannot do this yet. Update the engine.",
  "skills.problem.limited":
    "The engine refused this: the skill is too long, or there were too many requests.",
  "skills.problem.unconfirmed":
    "The engine did not confirm this. Check the skill, then try again.",

  "skills.page.empty": "No skills yet.",
  "skills.page.empty.hint": "Create a skill here or let a bot learn one.",
  "skills.loading": "Loading the skills…",
  "skills.created": "Skill created.",
  "skills.deleted": "Skill deleted.",

  "skills.bots.count": { one: "{count} bot", other: "{count} bots" },
  "skills.column.bots": "Used by",
  "skills.column.updated": "Changed",
  "skills.select": "Select {title}",
  "skills.select.page": "Select all skills on this page",
  "skills.filter.state": "State",
  "skills.filter.all": "All",
  "skills.filter.bot.any": "Bot: any",
  "skills.sort": "Sort",
  "skills.sort.updated": "Last changed",
  "skills.sort.title": "Title",
  "skills.bulk": "Manage the selected skills",
  "skills.bulk.count": { one: "{count} selected", other: "{count} selected" },
  "skills.bulk.enable": "Turn on",
  "skills.bulk.disable": "Turn off",
  "skills.bulk.delete.question": {
    one: "Delete {count} skill?",
    other: "Delete {count} skills?",
  },
  "skills.bulk.delete.detail": "No bot can use a deleted skill.",
  "skills.bulk.clear": "Clear selection",
  "skills.bulk.changed": {
    one: "{count} skill changed.",
    other: "{count} skills changed.",
  },
  "skills.bulk.deleted": {
    one: "{count} skill deleted.",
    other: "{count} skills deleted.",
  },
  "skills.bulk.failed.unfit": "{count} not changed: too long or incomplete.",
  "skills.bulk.failed.conflict":
    "{count} not changed: changed elsewhere or the title is taken.",
  "skills.bulk.failed.gone":
    "{count} not changed: the skill or its original bot is gone.",

  "skills.approvals": "Enable skills or share them with all bots.",
} as const satisfies Area<"skills">;
