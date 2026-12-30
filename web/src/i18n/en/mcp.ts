import type { Area } from "../messages";

export default {
  "mcp.title": "MCP servers",
  "mcp.list": "Servers",
  "mcp.server": "MCP server",
  "mcp.serverOf": "Server {name}",
  "mcp.engine": "Engine",
  "mcp.empty": "No MCP servers yet.",
  "mcp.loading": "Loading the MCP servers…",
  "mcp.loadFailed": "Could not load the MCP servers.",
  "mcp.refreshFailed": "Could not refresh the MCP servers.",
  "mcp.checkConnection": "Check the connection to the engine.",
  "mcp.full": "All {max} servers are in use. Remove one to add another.",
  "mcp.nameTaken": "Another server already has this name.",
  "mcp.cancel": "Cancel",
  "mcp.keep": "Keep",
  "mcp.save": "Save",
  "mcp.saving": "Saving…",
  "mcp.saved": "Saved.",
  "mcp.moreActions": "More actions",
  "mcp.remove": "Remove",
  "mcp.remove.of": "Remove {name}",
  "mcp.remove.question": "Remove {name}?",
  "mcp.remove.confirm": "Remove server",
  "mcp.removing": "Removing…",

  "mcp.sections": "Connection sections",
  "mcp.section.signIn": "Sign-in",
  "mcp.section.edit": "Edit",

  "mcp.access.title": "Bot access",
  "mcp.access": "Access",
  "mcp.access.of": "Access for {name}",
  "mcp.access.button": "{users}, Access for {name}",
  "mcp.access.all": "All",
  "mcp.access.all.hint": "Includes future bots",
  "mcp.access.locked": "To choose individual bots, clear All first.",
  "mcp.bots": "Bots",
  "mcp.bots.of": "Bots for {name}",
  "mcp.bots.empty": "No bots yet.",
  "mcp.bots.all": "All bots",
  "mcp.bots.every": "All bots, including new ones",
  "mcp.bots.none": "No bots",
  "mcp.bots.count": { one: "{count} bot", other: "{count} bots" },

  "mcp.form.title": "Add MCP server",
  "mcp.form.add": "Add server",
  "mcp.form.name": "Server name",
  "mcp.form.name.example": "Docs search",
  "mcp.form.from": "Connect from",
  "mcp.form.type": "Connection type",
  "mcp.form.command": "Command",
  "mcp.form.args": "Arguments",
  "mcp.form.args.hint": "One per line, without quotes.",
  "mcp.form.shell": "Enable Shell for this node in Settings → Nodes.",
  "mcp.form.url": "Endpoint URL",
  "mcp.form.endsSignIn": "Saving this ends the server’s sign-in.",

  "mcp.invalid.name.empty": "Enter a name.",
  "mcp.invalid.name.long": "Use a shorter name, up to 64 bytes.",
  "mcp.invalid.url.empty": "Enter the server's endpoint URL.",
  "mcp.invalid.url.long": "Use a shorter URL, up to 1024 bytes.",
  "mcp.invalid.url.partial":
    "Enter a full URL, such as https://mcp.example.com/mcp.",
  "mcp.invalid.url.protocol": "Use an https:// URL.",
  "mcp.invalid.url.user": "Leave out the user name and password.",
  "mcp.invalid.url.query": "Leave out the query (?…).",
  "mcp.invalid.url.fragment": "Leave out the fragment (#…).",
  "mcp.invalid.url.spaces": "Leave out spaces.",
  "mcp.invalid.url.scheme": "Start the URL with http:// or https://.",
  "mcp.invalid.command.empty": "Enter the program to run.",
  "mcp.invalid.command.hidden":
    "Leave out line breaks, tabs, and hidden characters.",
  "mcp.invalid.command.spaces": "Leave out spaces at the end.",
  "mcp.invalid.command.args":
    "Enter only the program here, and its arguments below.",
  "mcp.invalid.command.name":
    "Enter a program name, such as npx, or its full path.",
  "mcp.invalid.args.many": "Use at most 64 arguments.",
  "mcp.invalid.args.hidden": "Leave out tabs and hidden characters.",
  "mcp.invalid.args.long":
    "Use a shorter command, up to 2048 bytes with its arguments.",
  "mcp.invalid.clientId": "Use only printable ASCII characters.",
  "mcp.invalid.scopes":
    "Separate scopes with spaces, without quotes or backslashes.",

  "mcp.node.missing": "Missing node",
  "mcp.node.unknown": "missing",
  "mcp.node.unknown.text": "Node not found.",
  "mcp.node.unapproved": "not approved",
  "mcp.node.unapproved.text":
    "Node not approved. Approve it and allow MCP in Nodes.",
  "mcp.node.mcpNotAllowed": "MCP not allowed",
  "mcp.node.mcpNotAllowed.text":
    "MCP is not allowed on this node. Allow it in Nodes.",
  "mcp.node.offline": "offline",
  "mcp.node.offline.text": "Node offline.",
  "mcp.node.mcpNotOffered": "MCP not offered",
  "mcp.node.mcpNotOffered.text":
    "This node does not offer MCP. Update it, or check its CROFFLE_NODE_SCOPES.",
  "mcp.node.shellNotAllowed": "Shell not allowed",
  "mcp.node.shellNotAllowed.text":
    "Shell is not allowed on this node. Allow it in Nodes.",
  "mcp.node.shellNotOffered": "Shell not offered",
  "mcp.node.shellNotOffered.text":
    "This node does not offer Shell. Check its CROFFLE_NODE_SCOPES.",

  "mcp.failed.endpoint":
    "Use a public https:// URL, or one in the engine's CROFFLE_MCP_ENDPOINTS.",
  "mcp.failed.conflict": "Something changed first. Try again.",
  "mcp.failed.full": "The engine already has 32 MCP servers. Remove one first.",
  "mcp.failed.limited": "Too many requests. Wait a moment and try again.",
  "mcp.failed.refused": "The engine refused this change. Try again.",
  "mcp.failed.forbidden": "This device can no longer change MCP servers.",
  "mcp.failed.add": "Could not add the server. Try again.",
  "mcp.failed.assign": "Could not save the access. Try again.",
  "mcp.failed.update": "Could not save the server. Try again.",
  "mcp.failed.remove": "Could not remove the server. Try again.",
  "mcp.failed.nodeScopes":
    "This node needs both MCP and Shell. Allow them in Nodes.",
  "mcp.failed.nodeCommand":
    "The engine refused this command. Leave out passwords, tokens, and keys.",
  "mcp.failed.nodeServer":
    "The engine refused this server. Check that the node is still paired.",

  "mcp.signIn.failed.browser":
    "This app could not open your web browser. Try again.",
  "mcp.signIn.failed.unreachable":
    "Could not reach the server's sign-in, or it has none.",
  "mcp.signIn.failed.unavailable":
    "The engine could not do this now. Try again.",
  "mcp.signIn.failed.endpoints":
    "List this server's sign-in addresses in the engine's CROFFLE_MCP_ENDPOINTS.",
  "mcp.signIn.failed.refused":
    "Sign-in refused. Check the client ID and scopes, or leave them empty.",
  "mcp.signIn.failed.changed": "The server changed on another device.",
  "mcp.signIn.failed.start": "Could not start the sign-in. Try again.",
  "mcp.signIn.failed.cancel": "Could not cancel the sign-in. Try again.",
  "mcp.signIn.failed.disconnect": "Could not disconnect. Try again.",

  "mcp.signIn.off": "Signing in is off. Check the engine's encryption key.",
  "mcp.signIn.insecure":
    "Signing in needs this app opened over https:// or on localhost.",
  "mcp.signIn.inBrowser": "Open Croffle in a web browser to sign in.",
  "mcp.signIn.loading": "Loading the sign-in…",
  "mcp.signIn.loadFailed": "Could not load the sign-in.",

  "mcp.signIn.row.running": "Signing in…",
  "mcp.signIn.row.done": "Signed in",
  "mcp.signIn.row.expired": "Sign-in expired. Reconnect needed.",
  "mcp.signIn.row.unfinished": "Sign-in did not finish",
  "mcp.signIn.state.app":
    "Finish signing in in your web browser. Keep this app open.",
  "mcp.signIn.state.waiting": "Waiting for the sign-in to finish.",
  "mcp.signIn.state.page": "Finish signing in on the provider's page.",
  "mcp.signIn.state.previous":
    "Sign-in did not finish. The previous sign-in is still used.",
  "mcp.signIn.state.unfinished": "Sign-in did not finish. Try again.",
  "mcp.signIn.state.done": "Signed in.",
  "mcp.signIn.state.expired": "Sign-in expired. Sign in again.",

  "mcp.signIn.start": "Start sign-in",
  "mcp.signIn.continue": "Continue to {host}",
  "mcp.signIn.cancel": "Cancel sign-in",
  "mcp.signIn.restart": "Start again",
  "mcp.signIn.again": "Sign in again",
  "mcp.signIn.disconnect": "Disconnect",
  "mcp.signIn.disconnect.question": "Disconnect {name}?",
  "mcp.signIn.advanced": "Advanced",
  "mcp.signIn.clientId": "Client ID (optional)",
  "mcp.signIn.clientId.typed": "Client ID: {id}",
  "mcp.signIn.scopes": "Scopes (optional)",
  "mcp.signIn.scopes.hint": "Separated by spaces.",
  "mcp.signIn.scopes.typed": "Scopes: {scopes}",
  "mcp.signIn.callback": "Callback URL",
  "mcp.signIn.callback.hint":
    "With your own client ID, allow this at the provider.",
  "mcp.signIn.callback.anyPort":
    "With your own client ID, allow this at the provider, with any port.",

  "mcp.note.added": "Added {name}.",
  "mcp.note.saved": "Saved {name}.",
  "mcp.note.removed": "Removed {name}.",
  "mcp.note.signInApp": "Sign in to {name} in your web browser.",
  "mcp.note.signInPage": "Continue to {host} to sign in to {name}.",
  "mcp.note.canceled": "Canceled the sign-in to {name}.",
  "mcp.note.disconnected": "Disconnected {name}.",
} as const satisfies Area<"mcp">;
