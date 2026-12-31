import type { Area } from "../messages";

export default {
  "nodes.title": "Nodes",
  "nodes.connected": "Connected computers",
  "nodes.description":
    "Manage the computers your bots can use and their access.",
  "nodes.devices.description":
    "Review the devices that can access your workspace.",
  "nodes.devices.connected": "Connected devices",
  "nodes.devices.explanation":
    "Revoking a device ends its access to this workspace. Manage the computers your bots use in Nodes.",
  "nodes.server.description": "Manage the Croffle server this app connects to.",
  "nodes.offline": "Connect to the engine to change nodes.",
  "nodes.loading": "The node list is loading.",
  "nodes.empty": "No nodes yet",
  "nodes.empty.paired": "No paired nodes",
  "nodes.cancel": "Cancel",

  "nodes.details": "Details",
  "nodes.details.open": "Node details",
  "nodes.details.description": "Name, connection and removal.",
  "nodes.state": "Connection",
  "nodes.state.unknown": "Unknown",
  "nodes.state.online": "Online",
  "nodes.state.offline": "Offline",
  "nodes.startThere": "Start it from the Croffle menu on that computer.",
  "nodes.name": "Name",
  "nodes.hostname": "Host name",
  "nodes.device": "Device",
  "nodes.pairedFrom": "Paired from",
  "nodes.address": "Address",
  "nodes.lastConnected": "Last connected",
  "nodes.lastConnected.never": "No connection recorded",
  "nodes.paired": "Paired",

  "nodes.permissions": "Permissions",
  "nodes.permissions.allowed": "Allowed scopes",
  "nodes.permissions.chosen": "{selected} of {total}",
  "nodes.permissions.missing": "Select at least one permission.",
  "nodes.pending": "Pending approval",
  "nodes.bots": "Bots",
  "nodes.bots.all": "All bots",
  "nodes.bots.allowed": "Allowed bots",
  "nodes.bots.access": "Bot access",
  "nodes.absent": "Not available: {names}",
  "nodes.absent.here": "Unavailable on this computer: {names}.",
  "nodes.absent.there": "Unavailable on that computer: {names}.",
  "nodes.absent.mcp":
    "This node is not offering MCP. Update it, or add mcp to CROFFLE_NODE_SCOPES there.",

  "nodes.access.review": "Review",
  "nodes.access.review.title": "Review access",
  "nodes.access.edit": "Edit access",
  "nodes.access.description": "Permissions and bot access.",
  "nodes.access.offline": "Connect to the engine to change access.",
  "nodes.access.approve": "Approve node",
  "nodes.access.save": "Save access",

  "nodes.withdraw": "Withdraw",
  "nodes.withdraw.question": "Withdraw every scope?",
  "nodes.withdraw.confirm": "Withdraw scopes",
  "nodes.revoke": "Revoke",
  "nodes.revoke.question": "Revoke {label}?",

  "nodes.server": "Server",
  "nodes.server.current": "Current server",
  "nodes.server.change": "Change server…",
} as const satisfies Area<"nodes">;
