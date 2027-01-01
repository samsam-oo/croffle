import type { Area } from "../messages";

export default {
  "policies.approvals": "Approvals",
  "policies.approvals.name": "approvals",
  "policies.approvals.unavailable": "Could not load approvals.",
  "policies.approvals.stale": "Could not refresh approvals.",
  "policies.approvals.missing": "No approval settings for this bot yet.",
  "policies.approvals.mode": "Approval mode",
  "policies.approvals.auto": "Auto",
  "policies.approvals.manual": "Manual",
  "policies.approvals.custom": "Custom",
  "policies.approvals.commands": "Commands and files",
  "policies.approvals.commands.hint":
    "Risky commands and file access on nodes.",
  "policies.approvals.mcp": "MCP tools",
  "policies.approvals.mcp.hint": "Server and app tool calls.",
  "policies.approvals.mcpSetup": "MCP setup",
  "policies.approvals.mcpSetup.hint":
    "Add or assign servers, rename app accounts.",
  "policies.approvals.computer": "Computer use",
  "policies.approvals.computer.hint":
    "Node input, signed-in browsing and web access.",
  "policies.approvals.channels": "Channel messages",
  "policies.approvals.channels.hint":
    "Risky posts, uploads, edits, deletions and platform API calls.",
  "policies.approvals.soul": "SOUL changes",
  "policies.approvals.soul.hint": "Edit or link SOUL.",
  "policies.approvals.skills": "Skills",
  "policies.approvals.schedules": "Schedules",
  "policies.approvals.schedules.hint": "Create or upgrade schedules.",
  "policies.approvals.bots": "Bot handoffs",
  "policies.approvals.bots.hint": "Message or delegate to another bot.",
  "policies.approvals.manage": "Croffle settings",
  "policies.approvals.manage.hint":
    "Change bots, models, nodes, channels and other settings.",

  "policies.asking.remembered": "Remembered answers",
  "policies.asking": "How often it asks back",
  "policies.asking.name": "how often it asks back",
  "policies.asking.unavailable":
    "How often it asks back is not available right now.",
  "policies.asking.stale": "Could not refresh how often it asks back.",
  "policies.asking.missing":
    "How often this bot asks back is not available yet.",
  "policies.asking.autonomous": "Rarely",
  "policies.asking.autonomous.hint":
    "Asks only when it cannot go on properly without an answer, or when a wrong guess would cost a lot or be hard to undo. Otherwise it picks something that can be undone and tells you what it assumed.",
  "policies.asking.balanced": "Normally",
  "policies.asking.balanced.hint":
    "Asks when it cannot find out by itself and the answer changes the result a lot.",
  "policies.asking.collaborative": "Often",
  "policies.asking.collaborative.hint":
    "Asks before every important choice, such as taste, direction or scope, with what it recommends. It decides small things by itself.",
  "policies.asking.approvals":
    "Asking back is not approving. Your approval settings stay the same whatever you choose.",
  "policies.asking.remembered.hint":
    "What the bot remembers so that it does not ask the same again. Once you forget an answer, it asks again when it needs to.",
  "policies.asking.remembered.none": "No remembered answers yet.",
  "policies.asking.remembered.failed": "Could not load the remembered answers.",
  "policies.asking.remembered.all": "Show all",
  "policies.asking.remembered.count": { one: "{count}", other: "{count}" },
  "policies.asking.forget.all": "Forget all",
  "policies.asking.forget.one": "Forget the answer to {question}",
  "policies.asking.forgetting": "Forgetting…",
  "policies.asking.forgotten": "Forgotten.",
  "policies.asking.forget.refused": "Not forgotten: the engine refused this.",
  "policies.asking.forget.limited":
    "Not forgotten: too many changes. Retry in a moment.",
  "policies.asking.forget.unreachable":
    "Not forgotten: the engine is unreachable.",

  "policies.permissions": "Permissions",
  "policies.permissions.name": "permissions",
  "policies.permissions.unavailable":
    "Permissions are not available right now.",
  "policies.permissions.stale": "Could not refresh the permissions.",
  "policies.permissions.missing":
    "This bot's permissions are not available yet.",
  "policies.permissions.manage": "Manage Croffle",
  "policies.permissions.manage.unsaved":
    "Turning this off was not saved. This bot still has access.",

  "policies.learning": "Automatic learning",
  "policies.learning.name": "automatic learning",
  "policies.learning.unavailable":
    "Automatic learning settings are not available right now.",
  "policies.learning.stale":
    "Could not refresh the automatic learning settings.",
  "policies.learning.missing":
    "This bot's automatic learning settings are not available yet.",
  "policies.learning.memory": "Learn memories",
  "policies.learning.dream": "Dream",
  "policies.learning.dream.needsMemory": "Turn on Learn memories first.",
  "policies.learning.dream.hour": "Dream hour",
  "policies.learning.dream.zone": "Dream time zone",
  "policies.learning.dream.zone.local": "Use my local time",
  "policies.learning.skills": "Learn skills",
  "policies.learning.steps": "Tool steps before a skill review",
  "policies.learning.steps.range": "Enter a whole number from {min} to {max}.",
  "policies.learning.enable": "Turn on new skills",

  "policies.ideas": "Ideas",
  "policies.ideas.loading": "Loading ideas…",
  "policies.ideas.loadFailed": "Could not load ideas.",
  "policies.ideas.empty": "No ideas in the last 24 hours.",
  "policies.ideas.stale":
    "That idea changed or expired. Check the latest suggestions.",
  "policies.ideas.snoozed": "Hidden for one hour.",
  "policies.ideas.dismissed": "This bot won’t suggest that idea again.",
  "policies.ideas.scheduled.new":
    "Automation created. Each run opens a new chat.",
  "policies.ideas.scheduled.existing":
    "Automation created for this bot’s primary direct chat.",
  "policies.ideas.skillSaved": "Skill draft saved and disabled.",
  "policies.ideas.schedule": "Create automation",
  "policies.ideas.skill": "Save skill draft",
  "policies.ideas.later": "Later (1 hour)",
  "policies.ideas.dismiss": "Don’t suggest again",
  "policies.ideas.cancel": "Cancel",
  "policies.ideas.schedule.prompt": "Prompt",
  "policies.ideas.schedule.cron": "Cron expression",
  "policies.ideas.schedule.cron.hint":
    "Minute, hour, day of month, month, weekday.",
  "policies.ideas.schedule.zone": "Automation time zone",
  "policies.ideas.schedule.place": "Runs in",
  "policies.ideas.schedule.place.existing": "Existing chat",
  "policies.ideas.schedule.place.new": "New chat each time",
  "policies.ideas.schedule.confirm": "Confirm automation",
  "policies.ideas.skill.title": "Skill title",
  "policies.ideas.skill.summary": "Summary",
  "policies.ideas.skill.content": "Instructions",
  "policies.ideas.skill.confirm": "Save disabled draft",
  "policies.ideas.problem.promptLong":
    "Shorten the prompt to 2,048 bytes or less.",
  "policies.ideas.problem.summaryLong":
    "Shorten the summary to 512 bytes or less.",
  "policies.ideas.problem.contentLong":
    "Shorten the instructions to 8,192 bytes or less.",
  "policies.ideas.problem.limited":
    "The limit for this action has been reached.",
  "policies.ideas.problem.schedule":
    "Check the prompt, five-field cron expression and time zone.",
  "policies.ideas.problem.skill":
    "Check the skill title, summary and instructions.",
  "policies.ideas.problem.unconfirmed":
    "Could not confirm this action. Check the latest ideas before trying again.",
} as const satisfies Area<"policies">;
