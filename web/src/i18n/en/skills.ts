import type { Area } from "../messages";

export default {
  "skills.skill": "Skill",
  "skills.readOnly": "Skill · Read only",
  "skills.allBots": "All bots",
  "skills.allBots.hint": "Bots you create later use it too.",
  "skills.thisBot": "This bot only",
  "skills.selectedBots": "Selected bots",
  "skills.selectedBots.hint": "Choose bots",
  "skills.selectedBots.detail": "The original bot keeps access.",
  "skills.activation.selected": {
    one: "{count} selected bot can use this skill.",
    other: "{count} selected bots can use this skill.",
  },
  "skills.sharing.question": "Which bots should use it?",
  "skills.ownerRemoved": "Original bot removed",
  "skills.search": "Search skill titles, content and bots",
  "skills.search.empty": "No matching skills.",
  "skills.empty": "No skills yet.",
  "skills.enabled": "Enabled",
  "skills.disabled": "Disabled",
  "skills.switch": "Enabled",
  "skills.enable": "Enable {title}",
  "skills.overridden": "This bot’s own skill of this name is used instead.",
  "skills.scope.all": "Every bot uses it, also ones you create later.",
  "skills.scope.one": "Only one bot uses it.",
  "skills.scope.bot": "Only {bot} uses it.",
  "skills.tooLong":
    "Too long to enable or to use for all bots. Shorten the steps to {size} bytes, and when to use it to 512.",
  "skills.incomplete":
    "Before it can be enabled or used for all bots, it needs both when to use it and the steps.",
  "skills.views": "Skill views",
  "skills.offline": "Connect to the engine to change skills.",
  "skills.cancel": "Cancel",

  "skills.new": "New skill",
  "skills.edit": "Edit skill",
  "skills.edit.action": "Edit",
  "skills.title": "Title",
  "skills.title.missing": "Enter a title.",
  "skills.title.long": "Shorten the title to {max} characters or less.",
  "skills.summary": "When to use it",
  "skills.summary.hint":
    "Bots see only this and the title until they need the skill.",
  "skills.summary.missing": "Write when to use it.",
  "skills.content": "Steps",
  "skills.content.hint": "Markdown, up to {size} bytes.",
  "skills.content.missing": "Write the steps.",
  "skills.shorten": "Shorten this to {size} bytes or less.",
  "skills.usedBy": "Used by",
  "skills.enableOnSave": "Enable when saved",
  "skills.enableOnSave.hint":
    "Any change disables a skill until it is enabled again.",
  "skills.create": "Create skill",
  "skills.creating": "Creating…",
  "skills.save": "Save",
  "skills.saving": "Saving…",
  "skills.form.taken":
    "Another shared skill already has this title. Choose another one. What you typed is still here.",
  "skills.form.changed":
    "The skill was changed elsewhere. What you typed is still here: check it, then save again.",

  "skills.promote": "Use for all bots",
  "skills.promote.question": "Use this skill for all bots?",
  "skills.promote.detail":
    "Every bot will use it, also ones you create later. A bot with its own skill of this name goes on using that one.",
  "skills.demote": "Use for one bot only…",
  "skills.demote.question": "Use this skill for one bot only?",
  "skills.demote.detail": "The other bots stop using it.",
  "skills.demote.confirm": "Use for one bot only",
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
    "That bot already has its own skill of this title. Choose another bot or rename one of them.",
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
  "skills.demoted": "The skill is now one bot’s own. It is in its profile.",
  "skills.deleted": "Skill deleted.",

  "skills.eachBot": "Original bot only",
  "skills.eachBot.hint": "Differs by skill.",
  "skills.bots.count": { one: "{count} bot", other: "{count} bots" },
  "skills.column.bots": "Used by",
  "skills.column.updated": "Changed",
  "skills.select": "Select {title}",
  "skills.select.page": "Select all skills on this page",
  "skills.filter.state": "State",
  "skills.filter.all": "All",
  "skills.filter.bot.any": "Bot: any",
  "skills.filter.scope": "Scope",
  "skills.filter.scope.any": "Scope: any",
  "skills.filter.scope.one": "One bot",
  "skills.filter.more": "Scope and sorting",
  "skills.sort": "Sort",
  "skills.sort.updated": "Last changed",
  "skills.sort.title": "Title",
  "skills.bulk": "Manage the selected skills",
  "skills.bulk.count": { one: "{count} selected", other: "{count} selected" },
  "skills.bulk.enable": "Turn on",
  "skills.bulk.disable": "Turn off",
  "skills.bulk.bots": "Change bots",
  "skills.bulk.bots.short": "Bots",
  "skills.bulk.bots.detail": {
    one: "Applies to {count} skill.",
    other: "Applies to {count} skills.",
  },
  "skills.bulk.bots.apply": "Apply",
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
