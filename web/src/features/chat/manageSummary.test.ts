import { describe, expect, it } from "vitest";

import type { Json } from "../connection/http";
import { newConfig } from "../settings/channels";
import type { ManageOp, ManageRequest } from "./manage";
import { manageSummary } from "./manageSummary";

const engine = {
  bots: [
    { id: 1, name: "Juniper", sessionId: 10n },
    { id: 2, name: "Maple", sessionId: 20n },
  ],
  nodes: [{ id: 4, scopes: 3, online: true, name: "Studio Mac" }],
  devices: [],
  deviceId: 3n,
};

/** A body as it arrives, with exact numbers. */
function body(value: object): NonNullable<ManageRequest["body"]> {
  return JSON.parse(JSON.stringify(value), (_key, item: unknown) =>
    typeof item === "number" ? BigInt(item) : item,
  ) as Record<string, Json>;
}

function summarize(op: ManageOp, value: object, id?: number) {
  const { rows } = manageSummary(
    { op, body: body(value), ...(id === undefined ? {} : { id }) },
    engine,
  );
  return { rows: Object.fromEntries(rows) };
}

describe("a request in words", () => {
  it("tells who and what a new open Slack connection reaches", () => {
    const { rows } = summarize("change_channels", {
      op: "save",
      config: {
        ...newConfig("slack", "Support", 1),
        grants: [{ bot: 2, send: true, react: false }],
      },
    });
    expect(rows).toEqual({
      Channel: "Slack · Support",
      Bot: "Juniper",
      Where: "every channel the bot can see",
      Who: "everyone",
      "On its own": "Maple: send",
      Answers: "mentions, replies to it, direct messages",
      "Reads platform history": "Yes",
      "App tools": "On",
      Memory:
        "Memory and your profile, for everyone it answers, also in channels",
      "The rest": "Croffle’s defaults",
    });
  });

  it("shows every positive and negative action permission rule and its API scope", () => {
    const { rows } = summarize("change_channels", {
      op: "patch",
      id: "abc",
      revision: 2,
      config: {
        permissions: {
          "2": { "*": true, "messages.delete": false, "api.*": true },
          "1": { "files.upload": true },
        },
      },
    });
    expect(rows["Action permissions"]).toBe(
      "Juniper: files.upload allow; Maple: * allow, messages.delete deny, api.* allow",
    );
  });

  it("tells when older messages can be looked up, by answers or by a bot", () => {
    const patch = (config: object) =>
      summarize("change_channels", {
        op: "patch",
        id: "abc",
        revision: 2,
        config,
      });
    const answers = patch({ rules: { platform_history: true } });
    expect(answers.rows["Reads platform history"]).toBe("Yes");
    const alone = patch({ grants: [{ bot: 2, history: true }] });
    expect(alone.rows["On its own"]).toBe("Maple: read history");
    const own = patch({ overrides: { C0EXAMPLE: { platform_history: true } } });
    expect(own.rows["Own rules in"]).toBe("C0EXAMPLE");
  });

  it("names every setting of a save that differs, and who shares its memory", () => {
    const start = newConfig("discord", "Team", 1);
    const { rows } = summarize("change_channels", {
      op: "save",
      config: {
        ...start,
        rate: 60,
        rate_minutes: 5,
        user_rate: 1,
        rules: {
          ...start.rules,
          memory_scope: "all",
          memory_in_rooms: true,
          answer_bots: true,
        },
      },
    });
    expect(rows["On its own"]).toBe("Juniper: send, react, read history");
    expect(rows["Limit in total"]).toBe("60 messages every 5 minutes");
    expect(rows["Limit per person"]).toBe("1 message every minute");
    expect(rows["Memory"]).toBe(
      "Memory and your profile, for everyone it answers, also in channels",
    );
    expect(rows["The rest"]).toBe("Not the defaults: answers other bots");
  });

  it("tells a changed limit, also when only a part of it is given", () => {
    const patch = (config: object) =>
      summarize("change_channels", {
        op: "patch",
        id: "abc",
        revision: 2,
        config,
      }).rows;
    expect(
      patch({ rate: 0, rate_minutes: 5, user_rate: 20, user_rate_minutes: 5 }),
    ).toEqual({
      "Limit in total": "No limit",
      "Limit per person": "20 messages every 5 minutes",
      ID: "abc",
    });
    expect(patch({ rate: 30, user_rate_minutes: 10 })).toEqual({
      "Limit in total": "30 messages in the same time as now",
      "Limit per person": "Same number of messages, every 10 minutes",
      ID: "abc",
    });
  });

  it("grants the bot of a new connection what the engine gives it, unless told", () => {
    const config = { provider: "slack", name: "Team", owner: 1 };
    const own = (value: object) =>
      summarize("change_channels", { op: "save", ...value }).rows["On its own"];
    expect(own({ config })).toBe("Juniper: send, react, read history");
    expect(own({ config: { ...config, grants: [] } })).toBe("Nothing");
    expect(own({ config: { ...config, provider: "outgoing" } })).toBe(
      "Nothing",
    );
  });

  it("takes what a save leaves out as off, like the engine", () => {
    const { rows } = summarize("change_channels", {
      op: "save",
      id: "abc",
      revision: 2,
      config: { provider: "discord", name: "Team", owner: 1 },
    });
    expect(rows).not.toHaveProperty("Limit in total");
    expect(rows).toMatchObject({
      Status: "Off",
      Where: "None",
      Who: "None",
      "On its own": "Nothing",
      Answers: "Nothing, it only reads",
      "Reads platform history": "No",
      Memory: "Off",
    });
  });

  it("shows only what a change gives", () => {
    const { rows } = summarize("change_channels", {
      op: "patch",
      id: "abc",
      revision: 2,
      config: { all_users: true, rules: { dm: true, app_tools: true } },
    });
    expect(rows).toEqual({
      Who: "everyone",
      "Answers direct messages": "Yes",
      "Uses app tools": "Yes",
      ID: "abc",
    });
  });

  it("names an MCP server's address, caller, and bots", () => {
    expect(
      summarize("change_mcp", {
        op: "add",
        name: "Notes",
        url: "https://notes.example.com/mcp",
        bot_ids: [1, 2],
      }).rows,
    ).toEqual({
      Name: "Notes",
      Address: "https://notes.example.com/mcp",
      Bots: "Juniper, Maple",
      "Called from": "This engine",
    });
    expect(
      summarize("change_mcp", {
        op: "add",
        name: "Files",
        stdio: { command: "npx", args: ["-y", "a b"] },
        node_id: 4,
        bot_ids: null,
      }).rows,
    ).toEqual({
      Name: "Files",
      Command: 'npx -y "a b"',
      Node: "Studio Mac",
      Bots: "All bots, including new ones",
    });
  });

  it("names what an MCP server is changed to", () => {
    const { rows } = summarize("change_mcp", {
      op: "update",
      id: "abc",
      name: "Notes",
      url: "https://notes.example.com/v2/mcp",
    });
    expect(rows).toEqual({
      ID: "abc",
      Name: "Notes",
      Address: "https://notes.example.com/v2/mcp",
      "Called from": "This engine",
    });
    expect(
      summarize("change_mcp", {
        op: "update",
        id: "abc",
        name: "Files",
        stdio: { command: "npx" },
        node_id: 4,
      }).rows,
    ).toEqual({ ID: "abc", Name: "Files", Command: "npx", Node: "Studio Mac" });
  });

  it("names approvals as Settings does", () => {
    const approvals = {
      commands: "manual",
      mcp: "auto",
      mcp_setup: "manual",
      computer: "manual",
      bots: "auto",
    };
    const asks = summarize("set_approvals", { bot_id: 1, approvals });
    expect(asks.rows).toEqual({
      Bot: "Juniper",
      "Runs alone": "MCP tools, Bot handoffs",
      "Asks first": "Commands and files, MCP setup, Computer use",
    });
  });

  it("names what a node would allow, and its bots only when they change", () => {
    const node = { Node: "Studio Mac", Allows: "Shell, Files" };
    expect(summarize("node_scopes", { scopes: 3 }, 4).rows).toEqual(node);
    for (const [botIds, bots] of [
      [[1, 2], "Juniper, Maple"],
      [[], "No bots"],
      [null, "All bots, including new ones"],
    ] as const) {
      expect(
        summarize("node_scopes", { scopes: 3, bot_ids: botIds }, 4).rows,
      ).toEqual({ ...node, Bots: bots });
    }
  });

  it("tells what a bot would learn in the words of its settings", () => {
    expect(
      summarize("set_learning", {
        bot_id: 2,
        learning: {
          memory: false,
          dream: true,
          dream_hour: 0,
          dream_zone: "Asia/Seoul",
          skills: true,
          skill_steps: 25,
          auto_enable: true,
        },
      }).rows,
    ).toEqual({
      Bot: "Maple",
      "Learn memories": "No",
      Dream: "Yes",
      "Dream hour": "0",
      "Dream time zone": "Asia/Seoul",
      "Learn skills": "Yes",
      "Tool steps before a skill review": "25",
      "Turn on new skills": "Yes",
    });
  });

  it("names the linked node that a revoked device takes with it", () => {
    const entry = { paired_at: 0, last_ip: null, last_connected_at: null };
    const { cautions } = manageSummary(
      { op: "revoke_device", id: 9 },
      {
        ...engine,
        devices: [
          { ...entry, id: 9, kind: "device", client: "Safari on macOS" },
          {
            ...entry,
            id: 4,
            kind: "node",
            client: null,
            name: "Studio Mac",
            linked_device_id: 9,
          },
        ],
      },
    );
    expect(cautions.join(" ")).toMatch(/Studio Mac.*removed too/);
  });

  it("points to the exact request for a setting it cannot put in words", () => {
    expect(
      summarize("chat", { op: "rename", id: 7, future: { deep: true } }).rows,
    ).toEqual({ ID: "7", Future: "See the exact request" });
  });
});
