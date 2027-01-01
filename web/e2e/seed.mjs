/**
 * The state that the parts of the end-to-end demo (web/e2e/demo.mjs) start
 * from when another part already checks how the app gets there: an owner, the
 * bot croffle, and, if asked, both fake AI accounts with the bot's model
 * order and Manual approvals. It is made with the engine's own RPC, by a
 * device that the demo revokes afterwards.
 */
import { setTimeout as sleep } from "node:timers/promises";

import { LEAD } from "./explorer.mjs";
import { CLAUDE_CODE, approveCodex } from "./fakes.mjs";
import { RpcMethod, callRpc } from "./rpc.mjs";

const SIGN_IN_TIMEOUT_MS = 30_000;
const CONNECT_TIMEOUT_MS = 60_000;

/** The reply of one call, which must succeed. */
async function call(origin, key, method, body, target) {
  const answer = await callRpc(origin, key, method, body, target);
  if (answer.status < 200 || answer.status > 299) {
    throw new Error(
      `seed: RPC ${RpcMethod[method]} answered ${String(answer.status)}`,
    );
  }
  return answer.body;
}

/** Signs up the owner with the pairing `link`; returns the device's key. */
export async function seedOwner(link) {
  const { origin, hash } = new URL(link);
  const response = await fetch(`${origin}/api/pair`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      token: hash.slice("#pair=".length),
      kind: "device",
      username: "river_demo",
      name: "River",
    }),
  });
  if (!response.ok) {
    throw new Error(`seed: pairing answered ${String(response.status)}`);
  }
  const { id, key } = await response.json();
  // The first-use question, answered as the demo's first part does.
  await call(origin, key, RpcMethod.TELEMETRY_SET, {
    enabled: false,
    first: true,
  });
  return { id, key };
}

/** Creates the bot croffle without an AI; returns its ID. */
export async function seedBot(origin, key) {
  await call(origin, key, RpcMethod.BOT_CREATE, { name: LEAD });
  const [bot] = await call(origin, key, RpcMethod.BOTS_LIST);
  return bot.id;
}

/** Approves the running node `id` with every scope, for every bot. */
export async function seedGrant(origin, key, id) {
  const deadline = Date.now() + CONNECT_TIMEOUT_MS;
  const connected = async () =>
    (await call(origin, key, RpcMethod.NODES_LIST)).some(
      (node) => node.id === id && node.online === true,
    );
  while (!(await connected())) {
    if (Date.now() > deadline) throw new Error("seed: the node is not online");
    await sleep(50);
  }
  await call(
    origin,
    key,
    RpcMethod.NODE_SET_SCOPES,
    { scopes: 31, bot_ids: null },
    id,
  );
}

/**
 * Adds the account `label` of `provider` and signs it in; `prompted` does
 * the user's side once the sign-in shows its prompt.
 */
async function signIn(origin, key, provider, label, prompted) {
  const { id } = await call(origin, key, RpcMethod.AI_ACCOUNT_CREATE, {
    provider,
    label,
  });
  const login = (action, more) =>
    call(origin, key, RpcMethod.AI_LOGIN, { account_id: id, action, ...more });
  const deadline = Date.now() + SIGN_IN_TIMEOUT_MS;
  const until = async (answer, done) => {
    let now = answer;
    while (!done(now)) {
      if (now.phase === "failed" || Date.now() > deadline) {
        throw new Error(`seed: signing in to ${provider} did not finish`);
      }
      await sleep(50);
      now = await login("poll");
    }
  };
  await until(await login("start"), ({ url }) => typeof url === "string");
  await until(await prompted(login), ({ phase }) => phase === "done");
  return id;
}

/**
 * Signs in to both fake CLIs in `tools` and gives the bot `botId` the model
 * order `order(claude, codex)` of their account IDs and Manual approvals.
 */
export async function seedAi(origin, key, botId, tools, order) {
  const claude = await signIn(origin, key, "claude", "E2E Claude", (login) =>
    login("submit", { code: CLAUDE_CODE }),
  );
  const codex = await signIn(
    origin,
    key,
    "codex",
    "E2E Codex",
    async (login) => {
      await approveCodex(tools);
      return login("poll");
    },
  );
  await call(origin, key, RpcMethod.AI_SETTINGS_SET, {
    bot_id: botId,
    steps: order(claude, codex),
  });
  const { bots } = await call(origin, key, RpcMethod.AI_APPROVALS_GET);
  const { approvals } = bots.find((entry) => entry.bot_id === botId);
  await call(origin, key, RpcMethod.AI_APPROVALS_SET, {
    bot_id: botId,
    approvals: Object.fromEntries(
      Object.keys(approvals).map((kind) => [kind, "manual"]),
    ),
  });
}
