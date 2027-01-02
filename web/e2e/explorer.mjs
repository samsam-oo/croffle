/**
 * The chat explorer journey of the end-to-end demo (web/e2e/demo.mjs),
 * against its disposable engine with the fake Claude Code of
 * web/e2e/fakes.mjs signed in and `ai.default` on Claude Code. The demo
 * creates croffle before signing in. When this journey runs alone,
 * croffle has no AI choice of its own and answers with that default,
 * echoing what it was sent. The helper model, on Automatic, names a new
 * chat `fakeTitle` of its first message and organizes chats about invoices.
 *
 * On a wide screen: New chat opens a draft to the bots of the open chat, all
 * of them, the lead first; nothing
 * is made until its first message, which makes the chat, sends, and leaves
 * the focus in its empty message field. The draft keeps its text while
 * another chat is open or another bot is picked. A second bot "Scout" is
 * created with New bot on an account and a listed model of its own, which
 * answer for it from its first message on, and opens the draft to it, ready
 * to write in, without a chat in the list, since its unused General stays
 * out of it; it gets one from the draft. A chat renamed by hand ("Trip
 * plans") keeps its name.
 *
 * Chats is one list of every bot's chats and folders, new ones first, in
 * one order: a row dragged with the mouse lands above or below the row it
 * is held over, with a line on that edge meanwhile, and Alt+ArrowUp or
 * Alt+ArrowDown moves a focused row, or says it is already first. A
 * folder ("Travel", "Ideas") takes chats of any bot by dragging, which
 * reorder in it and are dragged out again; collapsing it removes its
 * contents. F2 renames a chat; a pinned chat shows under Pinned alone and
 * goes back to its folder unpinned. Archive on a row closes the open chat
 * and Undo brings it back; until an archived chat or folder is restored
 * no row or search result shows it. Settings → Archived chats lists both by
 * title with details and Restore, and opens the chat read only; Restore puts
 * them back in place with their messages and pins. Search then finds chats
 * by title and bot and says when nothing matches. The hint of a hovered New
 * chat stands clear of New bot beside it. Organize and New folder are among
 * Chat list options at the foot of the list, over their button. Organize
 * first only asks, in its place there: a double-click starts nothing, and
 * Escape closes the options, taking the question back.
 * Pressed again as "Confirm organize", it files the
 * related loose chats into a folder "Invoices" by their topic, leaving
 * unrelated chats and one moved by hand where they are; Undo takes it
 * back, and a second run, which puts the folders first again, on the rest
 * says it found no related chats, a notice that goes away by itself.
 * A chat goes by its own title, its bot or bots following.
 *
 * A chat with croffle and Scout is made from the draft too, by picking
 * both in Add people, with no name to give: it goes by its own title, with
 * croffle as the lead, which answers a message without a mention. A
 * message starting with "@Scout " (the mention chooser writes it; typing
 * "@sc" suggests Scout alone and Enter completes it; the sent message
 * marks it) is answered by Scout
 * alone, and a leading unknown mention, which matches no suggestion and
 * shows no error, by nobody. The fake echoes what each bot was sent, so the
 * replies prove that the group turn saw the room's own messages with their
 * speakers and that neither bot's direct chats were included on their own,
 * and the direct chats never show group messages. Asked to ask Scout (the
 * fake's scripted `RELAY`), croffle replies exactly "@Scout …" and Scout
 * answers the same message in the room as itself with "@croffle …", which
 * starts no third turn. No group draft, whoever it is to, offers an account,
 * model, effort, or Fast mode, and the message field stands where a direct
 * chat has it, also as a new chat goes from one bot to both; each bot
 * answers on its own saved AI. A draft to one named participant takes
 * commands as its direct chat does, so
 * "@Scout /run …" is a node command on Scout's own approvals (Auto, while
 * the full demo has set croffle's to Manual) that asks for no approval,
 * reaches no AI, and brings back the node's output (or, without a node,
 * the unavailable error). "@all" asks every participant at once, lead
 * first: a node command to several
 * cannot be sent, and each bot answers the one
 * message as itself on its own saved AI, once, short (the fake's `ROLL_CALL`); a reply
 * starting with a mention in such a batch asks no one; and while the batch
 * replies (the fake's `HOLD`), "Stop all replies" stops every reply of it
 * while another message to everyone, queued behind it, is still answered
 * by each. New chat from there is to croffle and Scout at once, both chosen
 * in To, which lists bots individually, never a saved group;
 * its first message makes another chat, on its own from the
 * first. Neither sees the other's messages, and renaming one ("Team
 * notes") leaves the other's name alone.
 *
 * On a 390px screen: the list fits without sideways scrolling, a group
 * chat opens by mouse with focus in Message, its participant suggestions stay
 * on screen, a second leading mention is
 * suggested and completed after the first, "@Scout @croffle @all …" goes
 * "To Scout, croffle" and each answers once, Back to chats returns focus to
 * its row,
 * and a row's quick actions open from the keyboard and close back onto
 * it. The keyboard moves a chat: Ctrl+X cuts the focused row, Escape lets
 * go, and Ctrl+V takes it out of its folder, puts it below a chat, or into
 * another folder. A
 * finger, through Chrome's own touch input: a quick swipe over a row moves
 * nothing (and scrolls the list when it overflows), and a long press opens
 * a chat's quick actions, which close as a drag carries it onto a folder,
 * with no chat opened. Every move is announced. A tap on
 * Organize asks within the screen, and a tap elsewhere takes the question
 * back. New chat on
 * the list, with the group chat still the open one, is to both its bots and
 * docks the draft at the bottom, like an open chat. Its recipients open
 * in a bottom sheet; unchecking Scout and tapping Write message leaves
 * just croffle.
 *
 * A reload on the wide screen then opens the chat used last and shows
 * every move as the engine saved it, and the run ends there with a chat of
 * croffle open.
 * Screenshots (with CROFFLE_E2E_SCREENSHOTS): explorer, explorer-new-bot,
 * explorer-search, explorer-organize-confirm, explorer-organized,
 * explorer-draft, explorer-recipients,
 * explorer-group, explorer-group-all, explorer-chats, explorer-narrow,
 * explorer-group-narrow, explorer-group-all-narrow,
 * explorer-organize-confirm-narrow, explorer-drag-narrow,
 * explorer-draft-narrow, explorer-recipients-narrow, settings-archived.
 */
import {
  CLAUDE_CODE,
  CLAUDE_MODELS,
  HOLD,
  INVOICES,
  RELAY,
  ROLL_CALL,
  fakeTitle,
} from "./fakes.mjs";
import {
  checkNewChatGrowth,
  checkNewChatLayout,
  checkSentComposer,
} from "./new-chat.mjs";
import { pickOption, selectedLabel } from "./select.mjs";

const STEP_TIMEOUT_MS = 30_000;
const DESKTOP = { width: 1280, height: 800 };
const NARROW = { width: 390, height: 844 };
/** The first bot the demo creates, also the lead of the group chat. */
export const LEAD = "croffle";
const OTHER = "Scout";
/** Who a chat with both bots is with, the lead first. */
const BOTH = `${LEAD}, ${OTHER}`;
/** The fake Claude Code's model Scout is created with. */
const PLAIN = CLAUDE_MODELS.find((entry) => entry.id === "e2e-plain");

function check(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

async function until(description, probe, timeout = STEP_TIMEOUT_MS) {
  const deadline = Date.now() + timeout;
  for (;;) {
    if (await probe()) {
      return;
    }
    if (Date.now() > deadline) {
      throw new Error(`explorer: timed out waiting for ${description}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

async function visible(locator) {
  await locator.waitFor({ state: "visible", timeout: STEP_TIMEOUT_MS });
  return locator;
}

async function gone(locator) {
  await locator.waitFor({ state: "detached", timeout: STEP_TIMEOUT_MS });
}

async function none(description, locator) {
  await until(`no ${description}`, async () => (await locator.count()) === 0);
}

function pause(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function focused(locator) {
  return locator.evaluate(
    (element) => element === element.ownerDocument.activeElement,
  );
}

function escaped(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** An accessible name or text starting with `text`. */
function startsWith(text) {
  return new RegExp(`^${escaped(text)}`);
}

function explorer(page) {
  return page.getByRole("navigation", { name: "Chats", exact: true });
}

/** The chats in the expanded folder `folder`. */
function contents(page, folder) {
  return explorer(page).getByRole("group", {
    name: `${folder} contents`,
    exact: true,
  });
}

/** The pinned chats, which show in no other list. */
function pinnedChats(page) {
  return explorer(page).getByRole("list", {
    name: "Pinned chats",
    exact: true,
  });
}

/** The rows of every chat and folder shown in `scope`. */
function rowsIn(scope) {
  return scope.locator("[data-tree-row]");
}

/** The bots of the journey, for a pattern. */
const ANY_BOT = `(?:${LEAD}|${OTHER})`;

/** The row of the folder or chat titled `title`. */
function row(scope, title) {
  return scope.getByRole("button", { name: startsWith(title) });
}

function selectedRow(page) {
  return explorer(page).locator('[aria-current="true"]');
}

/**
 * Whether a row carries a drag mark: `source` while it is dragged, `drop`
 * while it, a folder, would take the drop.
 */
async function marked(locator, mark) {
  return (await locator.getAttribute(`data-${mark}`)) === "true";
}

/** One of the explorer's status lines, such as for a move, says `text`. */
async function announced(page, text) {
  const statuses = explorer(page).getByRole("status");
  await until(`the announcement "${text}"`, async () =>
    (await statuses.allTextContents()).some((said) => said.trim() === text),
  );
}

function expanded(locator) {
  return locator
    .getAttribute("aria-expanded")
    .then((value) => value === "true");
}

/** Collapses an expanded tree row by clicking it. */
async function collapse(toggle) {
  if (await expanded(toggle)) {
    await toggle.click();
  }
  await until("a row to collapse", async () => !(await expanded(toggle)));
}

/**
 * The middle of `locator`, or with `edge`, a point near its top ("before")
 * or bottom ("after"), where a dragged row lands above or below it.
 */
async function center(locator, edge) {
  const box = await boxOf(locator, "a row to drag to");
  const share = edge === "before" ? 0.15 : edge === "after" ? 0.85 : 0.5;
  return { x: box.x + box.width / 2, y: box.y + box.height * share };
}

/**
 * Holds a mouse drag over `target` (at its `edge`, if given), nudging the
 * pointer the way a hand does so the page keeps getting drag events, until
 * `probe` holds. Rows shift and glide under a drag, so the target is measured
 * for every move, and `probe` only counts while it is still where the pointer
 * went.
 */
async function hoverDrag(page, target, description, probe, edge) {
  let held = await center(target, edge);
  await page.mouse.move(held.x, held.y, { steps: 6 });
  let nudge = 1;
  await until(description, async () => {
    const holds = await probe();
    const now = await center(target, edge);
    const still =
      Math.abs(now.x - held.x) <= 1 && Math.abs(now.y - held.y) <= 1;
    if (holds && still) {
      return true;
    }
    held = now;
    nudge = -nudge;
    await page.mouse.move(held.x + nudge * 2, held.y);
    return false;
  });
}

/**
 * Whether the line on the `edge` of the row `target` itself shows: in its own
 * list item, not in one of a chat inside it or of the folder around it.
 */
async function lineOn(target, edge) {
  const line = target.locator(
    `xpath=ancestor::li[1]/span[@data-edge="${edge}"]`,
  );
  return (await line.count()) === 1;
}

/**
 * Drags the row `source` with the mouse above ("before") or below
 * ("after") the row `target`: while held there, a line on that edge of the
 * target shows where it lands; then drops it.
 */
async function dropBeside(page, source, target, edge) {
  await source.hover();
  await page.mouse.down();
  await hoverDrag(
    page,
    target,
    `a line ${edge === "before" ? "above" : "below"} the row under a drag`,
    async () =>
      (await lineOn(target, edge)) && (await marked(source, "source")),
    edge,
  );
  await page.mouse.up();
  await none(
    "a drop line after the drop",
    explorer(page).locator("[data-edge]"),
  );
}

/**
 * Drags the chat row `source` with the mouse onto the folder row `folder`,
 * which is marked while it is held there; then drops it.
 */
async function dropInto(page, source, folder) {
  await source.hover();
  await page.mouse.down();
  await hoverDrag(
    page,
    folder,
    "the folder to take the dragged chat",
    async () =>
      (await marked(folder, "drop")) && (await marked(source, "source")),
  );
  await page.mouse.up();
  await none(
    "drag marks after a drop",
    explorer(page).locator('[data-source="true"], [data-drop="true"]'),
  );
}

/** The rows named `names` show in that order, top to bottom. */
async function inOrder(page, names, stage) {
  await until(`${stage}: ${names.join(", ")} in that order`, async () => {
    let last = -Infinity;
    for (const name of names) {
      const box = await row(explorer(page), name).first().boundingBox();
      if (box === null || box.y <= last) {
        return false;
      }
      last = box.y;
    }
    return true;
  });
}

/** How far the list scrolled, or null when it does not overflow. */
function listScroll(locator) {
  return locator.evaluate((element) => {
    for (let at = element.parentElement; at !== null; at = at.parentElement) {
      const { overflowY } = at.ownerDocument.defaultView.getComputedStyle(at);
      if (
        (overflowY === "auto" || overflowY === "scroll") &&
        at.scrollHeight > at.clientHeight + 1
      ) {
        return at.scrollTop;
      }
    }
    return null;
  });
}

/**
 * A finger on the page: touch input sent through Chrome's own input
 * pipeline with touch emulation on, so the page's touch listeners, its
 * long press, scrolling, and taps behave as on a phone.
 */
async function touchscreen(page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setTouchEmulationEnabled", {
    enabled: true,
    maxTouchPoints: 1,
  });
  const viewport = page.viewportSize() ?? NARROW;
  let at = { x: 0, y: 0 };
  const send = (type) =>
    cdp.send("Input.dispatchTouchEvent", {
      type,
      touchPoints: type === "touchEnd" ? [] : [{ x: at.x, y: at.y }],
    });
  return {
    async down(locator) {
      await locator.scrollIntoViewIfNeeded();
      at = await center(locator);
      await send("touchStart");
    },
    /** Slides to `to` in `steps` moves a frame apart. */
    async slide(to, steps) {
      const from = at;
      for (let step = 1; step <= steps; step += 1) {
        at = {
          x: from.x + ((to.x - from.x) * step) / steps,
          y: Math.min(
            viewport.height - 4,
            Math.max(4, from.y + ((to.y - from.y) * step) / steps),
          ),
        };
        await send("touchMove");
        await pause(16);
      }
    },
    where: () => at,
    up: () => send("touchEnd"),
    async close() {
      await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: false });
      await cdp.detach();
    },
  };
}

/**
 * The row state ("Replying", "Needs approval", …) a name may end with; the
 * row's parts join with a space before each comma.
 */
const STATE = String.raw`(\s*,\s*[A-Z][a-z]+( [a-z]+)?)?$`;

/** A chat's row: its title, then its bot or bots. */
function owned(scope, title, owner) {
  return scope.getByRole("button", {
    name: new RegExp(`^${escaped(title)}\\s*,\\s*${escaped(owner)}${STATE}`),
  });
}

async function expand(toggle) {
  await visible(toggle);
  if ((await toggle.getAttribute("aria-expanded")) !== "true") {
    await toggle.click();
    await until("a row to expand", async () => {
      return (await toggle.getAttribute("aria-expanded")) === "true";
    });
  }
}

function message(page) {
  return page.getByRole("textbox", { name: "Message", exact: true });
}

async function send(page, text) {
  await message(page).fill(text);
  await page.getByRole("button", { name: "Send message" }).click();
}

/** The chat's account and model button, in its header on a wide window. */
function chatPicker(page) {
  return page.getByRole("button", {
    name: /^Account and model for this chat: /,
  });
}

/**
 * The open group or draft to several bots offers no account, model, effort,
 * or Fast mode, and has its message field where `rest`, the box of a chat
 * with one bot, has it.
 */
async function noChoices(page, rest, stage) {
  await none(
    `${stage}: an AI choice`,
    page.getByRole("button", { name: /for this chat/ }),
  );
  const box = await boxOf(message(page), `${stage}: the message field`);
  check(
    Math.abs(box.y - rest.y) <= 0.5 &&
      Math.abs(box.height - rest.height) <= 0.5,
    `${stage}: the message field moved or resized (${JSON.stringify(rest)} to ${JSON.stringify(box)})`,
  );
}

/** The box of `locator`, which must have one. */
async function boxOf(locator, what) {
  const box = await locator.boundingBox();
  check(box !== null, `${what} has no box`);
  return box;
}

/** Let the recipient sheet finish rising before measuring its controls. */
async function sheetDocked(page, choices) {
  const { width, height } = page.viewportSize() ?? NARROW;
  await until("recipients to span the bottom of the screen", async () => {
    const box = await boxOf(choices, "the recipient sheet");
    return (
      Math.abs(box.x) <= 0.5 &&
      Math.abs(box.width - width) <= 0.5 &&
      Math.abs(box.y + box.height - height) <= 0.5
    );
  });
}

/** The search box stays at the same position and size after a layout change. */
async function sameBox(locator, original, stage) {
  const next = await boxOf(locator, `${stage}: the bot search`);
  check(
    Math.abs(next.x - original.x) <= 0.5 &&
      Math.abs(next.y - original.y) <= 0.5 &&
      Math.abs(next.width - original.width) <= 0.5 &&
      Math.abs(next.height - original.height) <= 0.5,
    `${stage}: the bot search moved or resized (${JSON.stringify(original)} to ${JSON.stringify(next)})`,
  );
}

/** `button` asks: from its box `closed` it grew left, around its name. */
async function grownLeft(button, closed) {
  const label = button.getByText("Organize", { exact: true });
  await until("Organize to grow left around its name", async () => {
    const open = await boxOf(button, "Confirm organize");
    const name = await boxOf(label, "the name of Organize");
    const right = open.x + open.width;
    return (
      Math.abs(right - closed.x - closed.width) <= 0.5 &&
      closed.x - open.x > closed.width &&
      name.x >= open.x &&
      name.x + name.width <= right
    );
  });
}

function conversation(page) {
  return page.getByRole("log", { name: /^Conversation (with|in) / });
}

/**
 * The replies of `bot` holding `token`: a reply's item starts with the
 * speaker's name (visible in a group, for screen readers only in a direct
 * chat), a user message's with "You".
 */
function replies(page, bot, token) {
  return conversation(page)
    .getByRole("listitem")
    .filter({ hasText: startsWith(bot) })
    .filter({ hasText: token });
}

async function oneReply(page, bot, token, stage) {
  const reply = replies(page, bot, token);
  await visible(reply.first());
  await new Promise((resolve) => setTimeout(resolve, 1_000));
  check((await reply.count()) === 1, `${stage}: not one reply from ${bot}`);
  return (await reply.textContent()) ?? "";
}

/**
 * Clicks the tool `name` of the first row named from `title`, shown only
 * while its row is hovered or holds the focus.
 */
async function rowTool(page, title, name) {
  await row(explorer(page), title).first().hover();
  // The focused row shows its tools too; either copy does the same.
  await explorer(page)
    .getByRole("button", { name, exact: true })
    .first()
    .click();
}

/** Opens a row's quick actions from its "Actions for" button and picks one. */
async function act(page, title, action) {
  // A pinned chat's shortcut comes first and offers the same actions.
  await rowTool(page, title, `Actions for ${title}`);
  const menu = await visible(
    page.getByRole("menu", { name: "Quick actions", exact: true }),
  );
  await menu.getByRole("menuitem", { name: action, exact: true }).click();
  await gone(menu);
}

function dialog(page, name) {
  return page.getByRole("dialog", { name, exact: true });
}

/**
 * Opens Settings from the app controls at its page Archived chats. Returns
 * the Settings region, that page, and the archived items on it.
 */
async function archivedChats(page) {
  await page
    .getByRole("group", { name: "App controls", exact: true })
    .getByRole("button", { name: "Settings", exact: true })
    .click();
  const settings = await visible(
    page.getByRole("region", { name: "Settings", exact: true }),
  );
  await settings
    .getByRole("navigation", { name: "Settings sections", exact: true })
    .getByRole("button", { name: "Archived chats", exact: true })
    .click();
  const shown = await visible(
    settings
      .getByRole("region", { name: "Archived chats", exact: true })
      .first(),
  );
  const items = shown
    .getByRole("list", { name: "Archived", exact: true })
    .getByRole("listitem");
  return { settings, shown, items };
}

/** The button restoring the archived chat or folder `title`. */
function restore(scope, title, kind = "chat") {
  return scope.getByRole("button", {
    name: `Restore ${kind}: ${title}`,
    exact: true,
  });
}

/**
 * The open direct chat: its header names it, and unless `current` is
 * false, its row is the current one.
 */
async function opened(page, bot, title, stage, current = true) {
  if (current) {
    await visible(
      selectedRow(page).and(
        explorer(page).getByRole("button", { name: startsWith(title) }),
      ),
    ).catch((error) => {
      throw new Error(`${stage}: ${title} is not the current row`, {
        cause: error,
      });
    });
  }
  await visible(
    page.getByRole("log", { name: `Conversation with ${bot}`, exact: true }),
  );
  await visible(
    page
      .getByRole("region", { name: `${title}, ${bot}`, exact: true })
      .getByText(title, { exact: true })
      .first(),
  );
}

/**
 * The open chat `title` with several bots: its row is the current one, and
 * its header, log, and message form name it by its title alone. Returns
 * the header.
 */
async function inGroup(page, title, stage) {
  await visible(
    selectedRow(page).and(
      explorer(page).getByRole("button", { name: startsWith(title) }),
    ),
  ).catch((error) => {
    throw new Error(`${stage}: ${title} is not the current row`, {
      cause: error,
    });
  });
  await visible(
    page.getByRole("form", { name: `Message ${title}`, exact: true }),
  );
  await visible(
    page.getByRole("log", { name: `Conversation in ${title}`, exact: true }),
  );
  return visible(page.getByRole("region", { name: title, exact: true }));
}

/** The header of the chat `region` with both bots names them, croffle first. */
async function listsBoth(region) {
  return visible(
    region.getByRole("button", {
      name: new RegExp(`${escaped(BOTH)}.* Chat actions$`, "u"),
    }),
  );
}

/**
 * Waits until the earlier rows of the open chat have joined its log, which
 * they do a moment after the last press. It scrolls by itself to stay at its
 * end meanwhile, and a scroll closes a menu.
 */
async function logAtRest(page) {
  const log = page.getByRole("log").filter({ visible: true });
  const height = () => log.evaluate((element) => element.scrollHeight);
  let last = await height();
  let since = Date.now();
  await until("the log at rest", async () => {
    const now = await height();
    if (now !== last) {
      last = now;
      since = Date.now();
    }
    return Date.now() - since >= 1000;
  });
}

/**
 * Opens Chat details from the menu of the heading `opener` of the chat `title`
 * with both bots, which lists them, the lead first and marked, and goes back to the
 * chat, with the focus on `opener`.
 */
async function checkDetails(page, opener, title, stage, { fits, axe }) {
  await logAtRest(page);
  await opener.click();
  await page
    .getByRole("menuitem", { name: "Chat details", exact: true })
    .click();
  const details = await visible(
    page.getByRole("region", { name: "Chat details", exact: true }),
  );
  await visible(details.getByText(title, { exact: true }));
  const bots = details
    .getByRole("list", { name: "Participants", exact: true })
    .getByRole("listitem");
  await visible(bots.first().getByText(LEAD, { exact: true }));
  await visible(bots.first().getByText("Lead", { exact: true }));
  await visible(bots.last().getByText(OTHER, { exact: true }));
  await fits(page, stage);
  await axe(page, stage);
  await details
    .getByRole("button", { name: "Back to chat", exact: true })
    .click();
  await gone(details);
  await until("focus back on the group title", () => focused(opener));
}

/** The draft of a new chat, shown in place of a chat. */
function newChatDraft(page) {
  return page.getByRole("region", { name: "New chat", exact: true });
}

/** The draft's button naming who the new chat goes to, `names` if given. */
function recipient(page, names) {
  return newChatDraft(page).getByRole("button", {
    name: names === undefined ? /^To / : `To ${names}`,
    ...(names === undefined ? {} : { exact: true }),
  });
}

/** Opens the draft of a new chat, to `names` if given. */
async function openDraft(page, stage, names) {
  await explorer(page)
    .getByRole("button", { name: "New chat", exact: true })
    .click();
  await visible(newChatDraft(page));
  await visible(recipient(page, names)).catch((error) => {
    throw new Error(`${stage}: the draft is not to ${String(names)}`, {
      cause: error,
    });
  });
  await visible(message(page));
}

/** Only the picker, not the private composer, is available while choosing. */
async function recipientDialog(page) {
  const choices = await visible(
    page.getByRole("dialog", { name: "New chat", exact: true }),
  );
  await none(
    "the private message field while choosing recipients",
    message(page),
  );
  return choices;
}

/** Opens To with the draft's recipients checked. */
async function openRecipients(page) {
  await recipient(page).click();
  return recipientDialog(page);
}

/** Starts a fresh selection without bringing along the private bot. */
async function addPeople(page) {
  await newChatDraft(page)
    .getByRole("button", { name: "Add people", exact: true })
    .click();
  return recipientDialog(page);
}

function botChoice(choices, name, checked) {
  return choices.getByRole("checkbox", { name, exact: true, checked });
}

async function bothChosen(choices) {
  for (const bot of [LEAD, OTHER]) {
    await visible(botChoice(choices, bot, true));
  }
}

function writeMessage(choices) {
  return choices.getByRole("button", { name: "Write message", exact: true });
}

/** Replaces the draft's only recipient without sending its message. */
async function pickRecipient(page, from, to) {
  const choices = await openRecipients(page);
  await botChoice(choices, from, true).click();
  await botChoice(choices, to, false).click();
  await writeMessage(choices).click();
  await gone(choices);
  await visible(recipient(page, to));
}

/**
 * Sends `text` as the first message of the draft to the bot `bot`: the
 * chat it makes opens, ready for the next message, and gets its name from
 * the helper model. Returns that name.
 */
async function startChat(page, bot, text, stage) {
  await send(page, text);
  const title = fakeTitle(text);
  await opened(page, bot, title, stage);
  await gone(newChatDraft(page));
  await until(`${stage}: focus on its empty message field`, async () => {
    const field = message(page);
    return (await focused(field)) && (await field.inputValue()) === "";
  });
  await oneReply(page, bot, text, stage);
  return title;
}

/** Chat list options at the foot of the wide list: the button and its panel. */
function listOptions(page) {
  const named = { name: "Chat list options", exact: true };
  const foot = page.getByRole("group", { name: "App controls", exact: true });
  return {
    opener: foot.getByRole("button", named),
    panel: foot.getByRole("group", named),
  };
}

/** Opens Chat list options on a wide screen and returns the panel. */
async function openListOptions(page) {
  const { opener, panel } = listOptions(page);
  await opener.click();
  return visible(panel);
}

/** Makes the folder `title` on a wide screen and returns its row. */
async function newFolder(page, title) {
  const options = await openListOptions(page);
  await options
    .getByRole("button", { name: "New folder", exact: true })
    .click();
  await gone(options);
  const form = await visible(dialog(page, "New folder"));
  await form.getByRole("textbox", { name: "Folder name" }).fill(title);
  await form
    .getByRole("button", { name: "Create folder", exact: true })
    .click();
  await gone(form);
  return visible(row(explorer(page), title).first());
}

/** Renames the chat `title` to `next` in the open dialog Rename chat. */
async function renameTo(page, title, next) {
  const form = await visible(dialog(page, "Rename chat"));
  const field = form.getByRole("textbox", { name: "Chat name" });
  check(
    (await field.inputValue()) === title,
    "Rename does not start with the chat's title",
  );
  await field.fill(next);
  await form.getByRole("button", { name: "Rename", exact: true }).click();
  await gone(form);
}

/**
 * Signs in with the fake Claude Code on AI Accounts, opened from the chat
 * or draft shown on a wide screen, the shortest way to a bot that answers:
 * the engine's first sign-in connects the bot that chat or draft is to.
 */
export async function signInClaude(page) {
  const opener = page.getByRole("button", {
    name: "Sign in to AI in Settings",
    exact: true,
  });
  await opener.click();
  const settings = await visible(
    page.getByRole("region", { name: "Settings", exact: true }),
  );
  await settings
    .getByRole("region", { name: "AI Accounts", exact: true })
    .getByRole("button", { name: "Sign in with Claude", exact: true })
    .click();
  const signIn = await visible(dialog(page, "Sign in with Claude"));
  await signIn
    .getByLabel("Code from the sign-in page", { exact: true })
    .fill(CLAUDE_CODE);
  await signIn
    .getByRole("button", { name: "Submit code", exact: true })
    .click();
  await visible(signIn.getByText(/Claude is connected/).first());
  await signIn.getByRole("button", { name: "Done", exact: true }).click();
  await gone(signIn);
  await settings.getByRole("button", { name: "Close", exact: true }).click();
  await gone(settings);
  await visible(
    page.getByRole("button", {
      name: "Account and model for this chat: Claude 1 · Auto",
      exact: true,
    }),
  );
  await gone(opener);
}

/**
 * The chat explorer journey; `kit` lends the demo's `log`, `axe`,
 * `screenshot` (with its directory `shots`), `settled`, `inView`,
 * `assertNoHorizontalOverflow`, and the run's `tag`.
 */
export async function checkChatExplorer(page, kit) {
  const { tag, shots, log, axe, screenshot, settled } = kit;
  const fits = kit.assertNoHorizontalOverflow;
  await page.setViewportSize(DESKTOP);
  const nav = await visible(explorer(page));
  // The search is the first in Chats. A wide screen's grows into a panel
  // over the chat, whose results name the title first, as the rows do.
  const search = nav.getByRole("searchbox", { name: "Search chats" });
  const results = nav.getByRole("region", { name: "Chat search" });
  const result = (title, owner = ANY_BOT) =>
    results.getByRole("option", {
      name: new RegExp(`^${escaped(title)}.* ${owner}`),
    });
  const chatRow = (title) => row(nav, title).first();

  // A new chat is a draft until its first message, which makes the chat,
  // sends, and names it. A private word in each bot's direct chat; neither
  // reaches a chat with both on its own.
  const leadPrivate = `e2eprivate${tag}`;
  const before = await rowsIn(nav).count();
  await openDraft(page, "a new chat", LEAD);
  await checkNewChatGrowth(page);
  await message(page).fill(leadPrivate);
  await pause(1_000);
  check(
    (await rowsIn(nav).count()) === before,
    "a draft made a chat before its first message",
  );
  const leadTitle = await startChat(page, LEAD, leadPrivate, "a new chat");
  await checkSentComposer(page);
  check(
    (await rowsIn(nav).count()) === before + 1,
    "the first message did not make exactly one chat",
  );

  // A new bot, on a model chosen with its name, opens the draft to it
  // alone, ready to write in on that model, and has no chat to list.
  await nav.getByRole("button", { name: "New bot", exact: true }).click();
  const newBot = await visible(
    page
      .getByRole("main")
      .getByRole("region", { name: "New bot", exact: true }),
  );
  await visible(nav);
  await none("New bot dialog", dialog(page, "New bot"));
  await newBot.getByRole("textbox", { name: "Bot name" }).fill(OTHER);
  const account = newBot.getByRole("combobox", {
    name: "AI account",
    exact: true,
  });
  const ownModel = newBot.getByRole("combobox", { name: "Model", exact: true });
  check(
    (await selectedLabel(account)) === "Default" &&
      (await ownModel.count()) === 0,
    "New bot starts with an account or model chosen",
  );
  await pickOption(account, / \(Claude Code\)$/);
  await pickOption(ownModel, PLAIN.label);
  const setupUrl = new URL(page.url());
  check(
    setupUrl.pathname === "/chats/new-bot" && !setupUrl.search,
    "the bot's name or model changed the setup address",
  );
  await axe(page, "New bot with a model");
  await fits(page, "New bot with a model");
  await screenshot(page, shots, "explorer-new-bot");
  await newBot.getByRole("button", { name: "Create bot", exact: true }).click();
  await gone(newBot);
  await visible(recipient(page, OTHER)).catch((error) => {
    throw new Error(`after New bot: the draft is not to ${OTHER}`, {
      cause: error,
    });
  });
  await until("focus on the message to the new bot", () =>
    focused(message(page)),
  );
  await until("the new bot's own model in its draft", async () =>
    ((await chatPicker(page).getAttribute("aria-label")) ?? "").endsWith(
      ` · ${PLAIN.label}`,
    ),
  );
  await none("an open chat behind the new bot's draft", selectedRow(page));
  await pause(1_000);
  check(
    (await rowsIn(nav).count()) === before + 1,
    "a new bot lists a chat nobody used",
  );
  // One would go by its bot's name alone.
  await none(
    "an unused General in the list",
    nav.getByRole("button", { name: new RegExp(`^${ANY_BOT}$`) }),
  );
  await none("a chat called General", nav.getByText("General"));

  // The draft goes to the bot used last until another is picked, keeping
  // its text through both that and a look at another chat.
  const otherPrivate = `e2escoutprivate${tag}`;
  await chatRow(leadTitle).click();
  await opened(page, LEAD, leadTitle, "a chat opened over an empty draft");
  await openDraft(page, "a draft after using croffle", LEAD);
  await message(page).fill(otherPrivate);
  await chatRow(leadTitle).click();
  await opened(page, LEAD, leadTitle, "a chat opened over a draft");
  await openDraft(page, "the draft again");
  check(
    (await message(page).inputValue()) === otherPrivate,
    "the draft lost its text while another chat was open",
  );
  await pickRecipient(page, LEAD, OTHER);
  check(
    (await message(page).inputValue()) === otherPrivate,
    "picking a bot dropped the draft's text",
  );
  const otherTitle = await startChat(
    page,
    OTHER,
    otherPrivate,
    "a new chat with Scout",
  );
  await visible(
    replies(page, OTHER, `${otherPrivate} (model ${PLAIN.id})`).first(),
  );
  await visible(owned(nav, otherTitle, OTHER).first());
  await openDraft(page, "a draft after using Scout", OTHER);
  log("explorer: drafts make chats with either bot on their first message");

  // Chats of one bot are separate; one renamed by hand keeps its name.
  await pickRecipient(page, OTHER, LEAD);
  const ideasTitle = await startChat(page, LEAD, "Trip ideas", "another chat");
  await none(
    "another chat's message in a new chat",
    conversation(page).getByText(leadPrivate),
  );
  await act(page, ideasTitle, "Rename");
  await renameTo(page, ideasTitle, "Trip plans");
  await opened(page, LEAD, "Trip plans", "a chat renamed by hand");
  const tripWord = `e2etrip${tag}`;
  await send(page, tripWord);
  await oneReply(page, LEAD, tripWord, "Trip plans");
  await opened(page, LEAD, "Trip plans", "a renamed chat after its message");
  await openDraft(page, "a draft after using croffle again", LEAD);
  const checklist = await startChat(
    page,
    LEAD,
    "Packing checklist",
    "a third chat with croffle",
  );
  await inOrder(
    page,
    [checklist, "Trip plans", otherTitle, leadTitle],
    "new chats first",
  );
  log("explorer: the helper names chats; one renamed by hand keeps its name");

  // One list in one order: a row dragged with the mouse lands above or
  // below the row it is held over, with a line on that edge meanwhile, and
  // Alt+ArrowUp and Alt+ArrowDown move the focused row.
  await dropBeside(page, chatRow(leadTitle), chatRow("Trip plans"), "before");
  await announced(page, `Moved ${leadTitle} above Trip plans.`);
  await inOrder(
    page,
    [checklist, leadTitle, "Trip plans", otherTitle],
    "a chat dragged up",
  );
  await chatRow(leadTitle).focus();
  await page.keyboard.press("Alt+ArrowUp");
  await announced(page, `Moved ${leadTitle} above ${checklist}.`);
  check(
    await focused(chatRow(leadTitle)),
    "a chat moved by the keyboard lost the focus",
  );
  await page.keyboard.press("Alt+ArrowUp");
  await announced(page, `${leadTitle} is already first.`);
  await page.keyboard.press("Alt+ArrowDown");
  await announced(page, `Moved ${leadTitle} below ${checklist}.`);
  await inOrder(
    page,
    [checklist, leadTitle, "Trip plans", otherTitle],
    "a chat moved by the keyboard",
  );

  // Folders hold chats of any bot, stand among the chats, and hold no
  // folders. Chats are dragged in, within, and out again.
  const travel = await newFolder(page, "Travel");
  const travelContents = contents(page, "Travel");
  await expand(travel);
  await dropInto(page, chatRow(checklist), travel);
  await announced(page, `Moved ${checklist} into Travel.`);
  await expand(travel);
  await visible(row(travelContents, checklist));
  await dropInto(page, chatRow(otherTitle), travel);
  await announced(page, `Moved ${otherTitle} into Travel.`);
  await visible(row(travelContents, otherTitle));
  check(
    (await row(nav, checklist).count()) === 1 &&
      (await row(nav, otherTitle).count()) === 1,
    "a chat in a folder also shows outside it",
  );
  await dropBeside(page, chatRow(otherTitle), chatRow(checklist), "before");
  await announced(page, `Moved ${otherTitle} above ${checklist}.`);
  await inOrder(page, ["Travel", otherTitle, checklist], "within a folder");
  await dropBeside(page, chatRow(otherTitle), chatRow("Trip plans"), "after");
  await announced(page, `Moved ${otherTitle} below Trip plans.`);
  await none(
    "a chat still in the folder it left",
    row(travelContents, otherTitle),
  );
  const ideas = await newFolder(page, "Ideas");
  const ideasContents = contents(page, "Ideas");
  await dropBeside(page, ideas, chatRow("Trip plans"), "after");
  await announced(page, "Moved Ideas below Trip plans.");
  await inOrder(
    page,
    ["Travel", leadTitle, "Trip plans", "Ideas", otherTitle],
    "a folder dragged among the chats",
  );
  await dropInto(page, chatRow("Trip plans"), ideas);
  await announced(page, "Moved Trip plans into Ideas.");
  await expand(ideas);
  await visible(row(ideasContents, "Trip plans"));
  // A collapsed folder leaves its contents out of the list, and opens under
  // a chat held over it, so the drag goes on to a chat inside.
  await collapse(ideas);
  await none("a chat of a collapsed folder", row(nav, "Trip plans"));
  await chatRow(otherTitle).hover();
  await page.mouse.down();
  await hoverDrag(page, ideas, "Ideas to open under a held chat", () =>
    expanded(ideas),
  );
  await hoverDrag(
    page,
    chatRow("Trip plans"),
    "a line above the chat in the opened folder",
    async () =>
      (await lineOn(chatRow("Trip plans"), "before")) &&
      !(await marked(ideas, "drop")),
    "before",
  );
  await page.mouse.up();
  await announced(page, `Moved ${otherTitle} above Trip plans.`);
  await inOrder(
    page,
    ["Ideas", otherTitle, "Trip plans"],
    "a chat dropped in the folder it opened",
  );
  await visible(row(ideasContents, otherTitle));
  await dropBeside(page, chatRow(otherTitle), chatRow(leadTitle), "after");
  await announced(page, `Moved ${otherTitle} below ${leadTitle}.`);
  log("explorer: chats and folders reordered; chats of any bot in folders");

  // F2 renames the focused chat.
  await chatRow(checklist).focus();
  await page.keyboard.press("F2");
  await renameTo(page, checklist, "Packing list");
  await visible(row(travelContents, "Packing list"));

  // Pinned, a chat shows under Pinned alone; unpinned, in its folder again.
  await act(page, "Trip plans", "Pin");
  await visible(row(pinnedChats(page), "Trip plans"));
  check(
    (await row(nav, "Trip plans").count()) === 1,
    "a pinned chat also shows in its folder",
  );
  await act(page, "Trip plans", "Unpin");
  await visible(row(ideasContents, "Trip plans"));
  await none("the Pinned chats with nothing pinned", pinnedChats(page));

  // Closing a chat archives it: the open, pinned chat leaves the list and
  // search, and another chat opens. Undo brings it back at once.
  await chatRow("Packing list").click();
  await opened(page, LEAD, "Packing list", "the chat to archive");
  await act(page, "Packing list", "Pin");
  await visible(row(pinnedChats(page), "Packing list"));
  const archive = async () => {
    await rowTool(page, "Packing list", "Archive Packing list");
    await visible(nav.getByText("Archived Packing list", { exact: true }));
    // Its 2.5 seconds do not count while the mouse is on it.
    await nav.getByRole("button", { name: "Undo", exact: true }).hover();
    await none("an archived chat in the list", row(nav, "Packing"));
    await none(
      "the archived chat still open",
      conversation(page).getByText("Packing checklist"),
    );
    await visible(selectedRow(page));
  };
  await archive();
  await nav.getByRole("button", { name: "Undo", exact: true }).click();
  await visible(row(pinnedChats(page), "Packing list"));
  await chatRow("Packing list").click();
  await opened(page, LEAD, "Packing list", "the chat brought back");
  await archive();
  await search.fill("packing");
  await visible(
    results.getByText("No matching chats or messages", { exact: true }),
  );
  await search.press("Escape");
  await gone(results);
  await none("an archived chat after a search", row(nav, "Packing"));

  // A folder is archived with its chats.
  await act(page, "Ideas", "Archive");
  await none("an archived folder", row(nav, "Ideas"));
  await none("a chat of an archived folder", row(nav, "Trip plans"));

  // The list has metadata; the chat opens read only, with a way back. Restoring
  // puts an item back in its place with its messages.
  const archived = await archivedChats(page);
  const { settings } = archived;
  await until("the archived folder and chat", async () => {
    return (await archived.items.count()) === 2;
  });
  const folderItem = archived.items.filter({
    has: page.getByRole("button", { name: /^Ideas Folder /u }),
  });
  const chatItem = archived.items.filter({
    has: page.getByRole("button", {
      name: /^Packing list Chat /u,
    }),
  });
  await visible(folderItem.getByText("Ideas", { exact: true }));
  await visible(folderItem.getByText("Folder · 1 chat", { exact: true }));
  await visible(chatItem.getByText("Packing list", { exact: true }));
  await visible(
    chatItem.getByText(`Chat · ${LEAD} · In Travel`, { exact: true }),
  );
  await none("a link in the archived chats", archived.shown.getByRole("link"));
  const chatButton = chatItem.getByRole("button", {
    name: /^Packing list Chat /u,
  });
  await chatButton.hover();
  const details = await visible(
    archived.shown.getByRole("complementary", {
      name: "Archived item details",
      exact: true,
    }),
  );
  await visible(restore(details, "Packing list"));
  await none(
    "a history action for a private archived chat",
    details.getByRole("button", { name: /^View history/ }),
  );
  await none(
    "an archived chat's messages in Settings",
    settings.getByText("Packing checklist"),
  );
  await settled(settings, "Settings → Archived chats");
  await axe(page, "Settings → Archived chats");
  await screenshot(page, shots, "settings-archived");
  await chatButton.click();
  await gone(settings);
  await oneReply(page, LEAD, "Packing checklist", "the archived chat");
  await visible(
    page.getByRole("button", { name: "Restore chat", exact: true }),
  );
  await none(
    "a message field in an archived chat",
    page.getByRole("textbox", { name: "Message", exact: true }),
  );
  await page
    .getByRole("button", { name: "Archived chats", exact: true })
    .click();
  await visible(archived.shown);
  await chatButton.hover();
  await restore(archived.shown, "Packing list").click();
  await until("the restored chat to leave Archived chats", async () => {
    return (await archived.items.count()) === 1;
  });
  await folderItem.getByRole("button", { name: /^Ideas Folder /u }).click();
  await restore(archived.shown, "Ideas", "folder").click();
  await visible(
    archived.shown.getByText("No archived chats.", { exact: true }),
  );
  await settings.getByRole("button", { name: "Close", exact: true }).click();
  await gone(settings);
  await visible(row(pinnedChats(page), "Packing list"));
  await expand(ideas);
  await visible(row(ideasContents, "Trip plans"));
  await chatRow("Packing list").click();
  await opened(page, LEAD, "Packing list", "the restored chat");
  await oneReply(page, LEAD, "Packing checklist", "the restored chat");
  await act(page, "Packing list", "Unpin");
  await visible(row(travelContents, "Packing list"));
  log(
    "explorer: archived chats and folders stay hidden until undone or " +
      "restored from Settings, messages kept",
  );

  // Search finds chats by title and by bot, and says when nothing does.
  await search.fill("packing");
  await visible(result("Packing list", LEAD));
  await none("a non-matching chat in the results", result("Trip plans"));
  await visible(row(ideasContents, "Trip plans"));
  await screenshot(page, shots, "explorer-search");
  await search.fill(OTHER.toLowerCase());
  await visible(result(otherTitle, OTHER));
  await none("a chat of croffle in a search for Scout", result("Packing"));
  await search.fill(`nothing-${tag}`);
  await visible(
    results.getByText("No matching chats or messages", { exact: true }),
  );
  await search.press("Escape");
  await gone(results);
  await visible(row(travelContents, "Packing list"));
  log("explorer: search finds chats by title and bot");

  // Organize files loose chats by their topic, on request: a chat
  // moved by hand stays where it was put, even loose, and the rest stay
  // loose. Undo takes it all back; a second run finds nothing more.
  const invoices = [];
  for (const month of ["March", "April", "May"]) {
    await openDraft(page, `a draft for ${month}`, LEAD);
    invoices.push(
      await startChat(page, LEAD, `Invoice ${month}`, `the chat of ${month}`),
    );
  }
  const [march, april, may] = invoices;
  await dropInto(page, chatRow(may), travel);
  await announced(page, `Moved ${may} into Travel.`);
  await expand(travel);
  await dropBeside(page, chatRow(may), chatRow(leadTitle), "after");
  await announced(page, `Moved ${may} below ${leadTitle}.`);
  // The New chat hint opens over the chat rows, clear of New bot beside it.
  await nav.getByRole("button", { name: "New chat", exact: true }).hover();
  const hint = nav.getByRole("tooltip");
  const hintBox = await boxOf(await visible(hint), "the hint of New chat");
  const shortcut = await boxOf(hint.locator("kbd"), "the New chat shortcut");
  check(
    await hint.evaluate((tooltip, { x, y, width, height }) => {
      const hit = tooltip.ownerDocument.elementFromPoint(
        x + width / 2,
        y + height / 2,
      );
      return tooltip.contains(hit);
    }, shortcut),
    "the chat list covers the New chat shortcut",
  );
  const newBotBox = await boxOf(
    nav.getByRole("button", { name: "New bot", exact: true }),
    "New bot",
  );
  check(
    hintBox.x + hintBox.width <= newBotBox.x ||
      newBotBox.x + newBotBox.width <= hintBox.x ||
      hintBox.y + hintBox.height <= newBotBox.y ||
      newBotBox.y + newBotBox.height <= hintBox.y,
    "the hint of New chat covers New bot",
  );
  await none(
    "Organize or New folder outside the list options",
    page.getByRole("button", { name: /^(Organize|New folder)$/ }),
  );
  const { opener: optionsButton } = listOptions(page);
  const options = await openListOptions(page);
  await none("the hint of New chat over the list options", hint);
  const organize = options.getByRole("button", {
    name: "Organize",
    exact: true,
  });
  const confirm = options.getByRole("button", {
    name: "Confirm organize",
    exact: true,
  });
  // It grows as it opens; `inView` waits until it rests.
  await kit.inView(page, "the open list options", { Options: options });
  const optionsBox = await boxOf(options, "Chat list options");
  const openerBox = await boxOf(optionsButton, "the list options' button");
  check(
    optionsBox.y + optionsBox.height <= openerBox.y,
    "the list options cover their button",
  );
  const organizeBox = await boxOf(organize, "Organize");
  await organize.dblclick({ timeout: 5_000 });
  await visible(confirm);
  await visible(
    options.getByRole("button", { name: "New folder", exact: true }),
  );
  const compactMode = options.getByRole("switch", { name: "Compact Mode" });
  check(
    !(await compactMode.isChecked()),
    "Compact Mode is on without being chosen",
  );
  const confirmBox = await boxOf(confirm, "Confirm organize");
  check(
    ["x", "y", "width", "height"].every(
      (side) => Math.abs(confirmBox[side] - organizeBox[side]) <= 0.5,
    ),
    "Organize moved or resized to ask",
  );
  await kit.inView(page, "the question before Organize", { Options: options });
  await fits(page, "the question before Organize");
  await axe(page, "the question before Organize");
  await screenshot(page, shots, "explorer-organize-confirm");
  await page.keyboard.press("Escape");
  await gone(options);
  await until("focus back on the list options", () => focused(optionsButton));
  await none("a folder nobody confirmed", row(nav, INVOICES.folder));
  const confirmed = async () => {
    await openListOptions(page);
    await organize.click();
    await confirm.click();
    await gone(options);
  };
  const filed = contents(page, INVOICES.folder);
  const organized = async (stage) => {
    await confirmed();
    await visible(nav.getByText("Organized chats", { exact: true }));
    await expand(chatRow(INVOICES.folder));
    for (const title of [march, april]) {
      await visible(row(filed, title)).catch((error) => {
        throw new Error(`${stage}: ${title} was not filed`, { cause: error });
      });
    }
    await visible(chatRow(may));
    check(
      (await rowsIn(filed).count()) === 2 &&
        (await row(ideasContents, "Trip plans").count()) === 1,
      `${stage}: Organize moved a chat it should leave`,
    );
  };
  await organized("Organize");
  // Keep the notice open while the accessibility check and screenshot run.
  const undoOrganize = nav.getByRole("button", { name: "Undo", exact: true });
  await undoOrganize.hover();
  await axe(page, "the chat explorer after Organize");
  await screenshot(page, shots, "explorer-organized");
  await undoOrganize.click();
  await visible(nav.getByText("Organizing undone", { exact: true }));
  await none("the undone folder", row(nav, INVOICES.folder));
  await visible(chatRow(march));
  await visible(chatRow(april));
  await organized("Organize after its Undo");
  await confirmed();
  const unrelated = nav.getByText("No related chats found", { exact: true });
  await visible(unrelated);
  await gone(unrelated);
  log(
    "explorer: Organize files related loose chats once confirmed, and Undo " +
      "takes it back",
  );

  // A chat with croffle and Scout, croffle first and so replying by
  // default, made by its first message like any other, with no setup.
  await visible(chatPicker(page));
  const directField = await boxOf(message(page), "a direct message field");
  await openDraft(page, "a draft for several bots", LEAD);
  await visible(chatPicker(page));
  const draftField = await boxOf(message(page), "the draft's message field");
  const choices = await addPeople(page);
  for (const bot of [LEAD, OTHER]) {
    await botChoice(choices, bot, false).click();
  }
  await bothChosen(choices);
  await axe(page, "the recipients of a new chat");
  await screenshot(page, shots, "explorer-recipients");
  await writeMessage(choices).click();
  await gone(choices);
  await visible(recipient(page, BOTH));
  await noChoices(page, draftField, "a draft to two bots");
  await axe(page, "the draft of a new chat");
  await screenshot(page, shots, "explorer-draft");
  const groupWord = `e2egroup${tag}`;
  const hello = `Hello team ${groupWord}`;
  await send(page, hello);
  const groupTitle = fakeTitle(hello);
  const header = await inGroup(page, groupTitle, "a new chat with two bots");
  const room = conversation(page);
  await checkDetails(
    page,
    await listsBoth(header),
    groupTitle,
    "the group participants",
    { fits, axe },
  );
  await noChoices(page, directField, "a group chat");
  await none(
    "a way to set up the AI in a group of connected bots",
    page.getByRole("button", { name: / in Settings$|^Select model$/ }),
  );

  // Without a mention the lead answers from the room, with neither bot's
  // direct chats included.
  const leadSaw = await oneReply(page, LEAD, groupWord, "the group's lead");
  check(
    !leadSaw.includes(leadPrivate) && !leadSaw.includes(otherPrivate),
    "the group's lead saw a direct chat",
  );
  await none(
    "a reply by Scout without a mention",
    replies(page, OTHER, groupWord),
  );

  // A leading mention picked from the chooser asks Scout alone, who sees
  // the room's earlier messages and neither direct chat.
  await page
    .getByRole("button", { name: "Mention a participant", exact: true })
    .click();
  const mention = await visible(
    page.getByRole("menu", { name: "Quick actions", exact: true }),
  );
  await mention.getByRole("menuitem", { name: OTHER, exact: true }).click();
  await gone(mention);
  await until("focus back on the message field", () => focused(message(page)));
  check(
    (await message(page).inputValue()) === `@${OTHER} `,
    "the mention chooser did not start the message with @Scout",
  );
  // Typed, a leading @ suggests the participants, filtered as it goes, and
  // Enter completes the one picked; focus never leaves the field.
  await message(page).fill("");
  await message(page).pressSequentially("@sc");
  const suggested = await visible(
    page.getByRole("listbox", { name: "Participants", exact: true }),
  );
  await visible(suggested.getByRole("option", { name: OTHER, exact: true }));
  check(
    (await suggested.getByRole("option").count()) === 1,
    "typing @sc did not suggest Scout alone",
  );
  check(await focused(message(page)), "the suggestions took the focus");
  await message(page).press("Enter");
  await gone(suggested);
  check(
    (await message(page).inputValue()) === `@${OTHER} `,
    "Enter on a suggestion did not complete @Scout",
  );
  const askedWord = `e2easked${tag}`;
  await message(page).pressSequentially(askedWord);
  await message(page).press("Enter");
  const otherSaw = await oneReply(page, OTHER, askedWord, "Scout in the group");
  const highlighted = replies(page, "You", askedWord).locator(
    ".mention-highlight",
  );
  check(
    (await highlighted.allTextContents()).join("|") === `@${OTHER}`,
    "the sent message does not mark its @Scout alone",
  );
  check(otherSaw.includes(groupWord), "Scout did not see the room's messages");
  check(
    !otherSaw.includes(leadPrivate) && !otherSaw.includes(otherPrivate),
    "Scout saw a direct chat in the group",
  );
  await none("a reply by the lead to @Scout", replies(page, LEAD, askedWord));
  await visible(room.getByText(`To ${OTHER}`, { exact: true }).first());

  // A leading mention of no participant matches no suggestion and cannot
  // be sent, without being marked as an error.
  const field = message(page);
  await field.fill("");
  await field.pressSequentially("@Nobody");
  await visible(page.getByText("No matching participants", { exact: true }));
  await field.pressSequentially(` e2eunknown${tag}`);
  await none(
    "the suggestions in the message's body",
    page.getByRole("listbox", { name: "Participants", exact: true }),
  );
  check(
    (await page.getByRole("button", { name: "Send message" }).isDisabled()) &&
      (await field.getAttribute("aria-invalid")) !== "true",
    "a mention of no participant can be sent or shows as an error",
  );
  await field.press("Enter");
  await new Promise((resolve) => setTimeout(resolve, 1_000));
  await none("a message to no participant", room.getByText(`e2eunknown${tag}`));
  await field.fill("");

  // One hop: asked to ask Scout, croffle replies with exactly "@Scout …",
  // and Scout answers the same message in the room, starting with
  // "@croffle", which starts no third turn.
  const ask = RELAY.replies[LEAD];
  const answer = RELAY.replies[OTHER];
  check(
    ask?.startsWith(`@${OTHER} `) && answer?.startsWith(`@${LEAD} `),
    "the fake's scripted relay does not fit the explorer's bots",
  );
  const items = room.getByRole("listitem");
  const start = await items.count();
  await send(page, RELAY.prompt);
  const asking = replies(page, LEAD, ask);
  const answering = replies(page, OTHER, answer);
  await visible(asking.getByText(ask, { exact: true }));
  await visible(answering.getByText(answer, { exact: true }));
  await until(
    "the user's message and both replies",
    async () => (await items.count()) === start + 3,
  );
  await pause(2_000);
  const relayed = await items.allTextContents();
  check(
    relayed.length === start + 3,
    "the back-mention of the lead started another turn",
  );
  const [said, asked, answered] = relayed.slice(start);
  check(
    said.startsWith("You") && said.includes(RELAY.prompt),
    "the relay did not start from the user's message",
  );
  check(
    asked.startsWith(LEAD) && asked.includes(ask) && !asked.includes(answer),
    "the lead did not ask Scout in a reply of its own",
  );
  check(
    answered.startsWith(OTHER) &&
      !answered.startsWith(LEAD) &&
      answered.includes(answer),
    "Scout did not answer the lead's question as itself",
  );
  check(
    (await asking.count()) === 1 && (await answering.count()) === 1,
    "the relay asked or answered more than once",
  );

  // Addressed to Scout, too, nothing can be chosen: it answers on its own
  // saved model.
  await message(page).fill(`@${OTHER} `);
  await noChoices(page, directField, "a group draft to Scout");
  const savedWord = `e2esaved${tag}`;
  await send(page, `@${OTHER} ${savedWord}`);
  const onSaved = await oneReply(page, OTHER, savedWord, "Scout's saved model");
  check(
    onSaved.includes(`${savedWord} (model ${PLAIN.id})`),
    "Scout did not answer the group on its own saved model",
  );

  // A command to Scout runs as in Scout's direct chat, on Scout's own
  // approvals: no approval card, no AI turn, and the node's output (or,
  // with no node, the unavailable error).
  const command = `%s group-${tag}`;
  const output = `croffle-group-${tag}`;
  const approvals = room.getByRole("article", {
    name: "Approval needed",
    exact: true,
  });
  const cards = await approvals.count();
  await send(page, `@${OTHER} /run printf croffle-${command}`);
  const ran = room.getByRole("listitem").filter({ hasText: output });
  const unavailable = room.getByText(/No online node with the needed scope/);
  await until(
    "the command's output or the unavailable error",
    async () => (await ran.count()) > 0 || (await unavailable.count()) > 0,
  );
  await pause(1_000);
  if ((await ran.count()) > 0) {
    check(
      (await ran.first().textContent())?.includes("[exit status 0]") === true,
      "the group's /run output has no exit status",
    );
  }
  check(
    (await approvals.count()) === cards,
    "Scout's command on Auto asked for approval in the group",
  );
  check(
    (await room.getByRole("listitem").filter({ hasText: command }).count()) ===
      1,
    "a command in the group reached an AI",
  );
  await axe(page, "a group chat");
  await screenshot(page, shots, "explorer-group");
  log(
    "explorer: the lead answers a group by default, @Scout only Scout; " +
      "the lead's @Scout gets one answer and no turn back; " +
      "@Scout /run runs on Scout's approvals",
  );

  // Several bots at once, each on its own saved AI. A node command to
  // several is refused before it is sent.
  const multiCommand = `e2emulti${tag}`;
  await message(page).fill(`@all /run printf ${multiCommand}`);
  await visible(
    page.getByText("A command goes to one participant. Mention only one.", {
      exact: true,
    }),
  );
  check(
    await page.getByRole("button", { name: "Send message" }).isDisabled(),
    "a node command to several participants can be sent",
  );
  await message(page).press("Enter");
  await pause(1_000);
  await none(
    "a node command to several participants",
    room.getByText(multiCommand),
  );
  const allWord = `${ROLL_CALL}all${tag}`;
  await message(page).fill(`@all ${allWord}`);
  await noChoices(page, directField, "a group draft to everyone");
  // Each answers the one message as itself, concurrently, on its bot's
  // saved AI.
  const sent = await items.count();
  await message(page).press("Enter");
  const leadAll = await oneReply(page, LEAD, allWord, "the lead for @all");
  const otherAll = await oneReply(page, OTHER, allWord, "Scout for @all");
  check(
    leadAll.includes(`${LEAD}: ${allWord}`) &&
      !leadAll.includes(`${OTHER}: `) &&
      !leadAll.includes(PLAIN.id),
    "the lead did not answer @all as itself on its own AI",
  );
  check(
    otherAll.includes(`${OTHER}: ${allWord} (model ${PLAIN.id})`) &&
      !otherAll.includes(`${LEAD}: `),
    "Scout did not answer @all as itself on its own saved AI",
  );
  const sentAll = replies(page, "You", allWord);
  await visible(sentAll.getByText(`To ${LEAD}, ${OTHER}`, { exact: true }));
  check(
    (await sentAll.locator(".mention-highlight").allTextContents()).join(
      "|",
    ) === "@all",
    "the sent message does not mark its @all",
  );
  check(
    (await items.count()) === sent + 3,
    "@all was not answered once by each participant",
  );
  check(
    (await message(page).inputValue()) === "",
    "the message to @all stayed in the field after it was sent",
  );
  // The draft, too, for the screenshot.
  await message(page).fill("@all ");
  await axe(page, "a group chat answered by every participant");
  await screenshot(page, shots, "explorer-group-all");
  await message(page).fill("");

  // A reply that starts with a mention, in a reply to several, asks no one:
  // the lead's "@Scout …" and Scout's "@croffle …" start no further turn.
  const known = await items.count();
  await send(page, `@all ${RELAY.prompt}`);
  await until(
    "the user's message and both scripted replies",
    async () => (await items.count()) >= known + 3,
  );
  await pause(2_000);
  const fanned = (await items.allTextContents()).slice(known);
  check(
    fanned.length === 3,
    "a reply to a message to several started another turn",
  );
  check(
    fanned.some((text) => text.startsWith(LEAD) && text.includes(ask)) &&
      fanned.some((text) => text.startsWith(OTHER) && text.includes(answer)),
    "each participant did not answer the scripted message to several",
  );

  // Stop all replies ends every reply of the batch, and another message to
  // everyone queued behind it is still answered by each.
  const stopped = (bot) =>
    items
      .filter({ hasText: startsWith(bot) })
      .filter({ hasText: "Reply stopped by" });
  const stoppedLead = await stopped(LEAD).count();
  const stoppedOther = await stopped(OTHER).count();
  const holdWord = `${HOLD}${tag}`;
  await send(page, `@all ${holdWord}`);
  const stopAll = await visible(
    page.getByRole("button", { name: "Stop all replies", exact: true }),
  );
  await none(
    "Stop the reply while several reply",
    page.getByRole("button", { name: "Stop the reply", exact: true }),
  );
  const queuedWord = `${ROLL_CALL}queued${tag}`;
  await send(page, `@all ${queuedWord}`);
  // The first press asks, and the button keeps its place to confirm. One that
  // follows within a double click is not taken for an answer.
  const stopBox = await boxOf(stopAll, "Stop all replies");
  const { x, y } = {
    x: stopBox.x + stopBox.width / 2,
    y: stopBox.y + stopBox.height / 2,
  };
  await page.mouse.click(x, y);
  await pause(400);
  await page.mouse.click(x, y);
  await until(
    "both replies of the batch to stop",
    async () =>
      (await stopped(LEAD).count()) === stoppedLead + 1 &&
      (await stopped(OTHER).count()) === stoppedOther + 1,
  );
  await oneReply(page, LEAD, queuedWord, "the lead for the queued @all");
  await oneReply(page, OTHER, queuedWord, "Scout for the queued @all");
  for (const bot of [LEAD, OTHER]) {
    await none(`${bot}'s stopped reply`, room.getByText(`${bot}: ${holdWord}`));
  }
  await none(
    "Stop all replies after the batch",
    page.getByRole("button", { name: "Stop all replies", exact: true }),
  );
  log(
    "explorer: @all answered by each bot on its own AI; a reply to several " +
      "asks no one; Stop all replies stops the batch and keeps the queue",
  );

  // A draft opened from a chat with both bots is to both, its lead first.
  // No group outlives its chat: My bots offers each bot individually,
  // also by search, and the draft makes another chat.
  await openDraft(page, "a draft after a chat with both bots", BOTH);
  const again = await openRecipients(page);
  await bothChosen(again);
  check(
    (await again
      .getByRole("list", { name: "My bots" })
      .getByRole("checkbox")
      .count()) === 2,
    "My bots should offer each bot once",
  );
  await none(
    "saved groups among recipients",
    again.getByText("Groups", { exact: true }),
  );
  const botSearch = again.getByRole("searchbox", {
    name: "Search friends and bots",
  });
  await botSearch.fill(groupTitle);
  await visible(
    again.getByText("No matching friends or bots", { exact: true }),
  );
  await botSearch.fill("");
  await bothChosen(again);
  await botChoice(again, OTHER, true).click();
  await visible(botChoice(again, OTHER, false));
  await page.keyboard.press("Escape");
  await gone(again);
  await visible(recipient(page, BOTH));
  const listed = await rowsIn(nav).count();
  const notesWord = `e2enotes${tag}`;
  await send(page, notesWord);
  const notesTitle = fakeTitle(notesWord);
  const second = "a second chat with the same bots";
  await listsBoth(await inGroup(page, notesTitle, second));
  check(
    (await rowsIn(nav).count()) === listed + 1,
    "a draft to the same bots did not make exactly one more chat",
  );
  // Neither bot sees the first chat's messages in the second one.
  const notesAsked = `e2enotesasked${tag}`;
  const leadNotes = await oneReply(page, LEAD, notesWord, second);
  await send(page, `@${OTHER} ${notesAsked}`);
  const otherNotes = await oneReply(page, OTHER, notesAsked, second);
  for (const saw of [leadNotes, otherNotes]) {
    check(
      !saw.includes(groupWord) && !saw.includes(askedWord),
      "a second chat with the same bots saw the first one's messages",
    );
  }
  await none(
    "the first chat's messages in the second",
    conversation(page).getByText(groupWord),
  );
  // Each has its own name, and both say who they are with.
  await act(page, notesTitle, "Rename");
  await renameTo(page, notesTitle, "Team notes");
  await inGroup(page, "Team notes", "the second chat renamed");
  await visible(owned(nav, "Team notes", BOTH).first());
  await visible(owned(nav, groupTitle, BOTH).first());
  // Nor does the first chat see the second one's, shown or sent to a bot.
  await chatRow(groupTitle).click();
  const firstAgain = "the first chat with both bots again";
  await listsBoth(await inGroup(page, groupTitle, firstAgain));
  await visible(conversation(page).getByText(queuedWord).first());
  await none(
    "the second chat's messages in the first",
    conversation(page).getByText(notesWord),
  );
  const laterWord = `e2elater${tag}`;
  await send(page, laterWord);
  const leadLater = await oneReply(page, LEAD, laterWord, firstAgain);
  check(
    !leadLater.includes(notesWord) && !leadLater.includes(notesAsked),
    "the first chat saw the messages of a second one with the same bots",
  );
  await fits(page, "the chat explorer with two chats of the same bots");
  await screenshot(page, shots, "explorer-chats");
  log(
    "explorer: New chat from a chat with both bots is to both and makes a " +
      "chat of its own",
  );

  // The group's messages stay out of the direct chats.
  for (const [bot, title] of [
    [OTHER, otherTitle],
    [LEAD, leadTitle],
  ]) {
    await chatRow(title).click();
    await opened(page, bot, title, `${bot}'s chat after the group`);
    for (const word of [groupWord, notesWord]) {
      await none(
        `group messages in ${bot}'s direct chat`,
        conversation(page).getByText(word),
      );
    }
  }
  await axe(page, "the chat explorer");
  await screenshot(page, shots, "explorer");
  log("explorer: group messages stay in the group");

  // A phone: the list, a group chat and back, keyboard quick actions, a new
  // chat, and moves by finger. It shows the open chat in place of the list;
  // Back to chats returns to the list with focus on the chat's row.
  await page.setViewportSize(NARROW);
  const back = page.getByRole("button", { name: "Back to chats", exact: true });
  await (await visible(back)).click();
  await visible(explorer(page));
  await until("focus on the open chat's row", () =>
    focused(selectedRow(page).first()),
  );
  await fits(page, "the chat explorer (narrow)");
  await axe(page, "the chat explorer (narrow)");
  await screenshot(page, shots, "explorer-narrow");
  const groupRow = chatRow(groupTitle);
  await groupRow.click();
  await visible(
    page.getByRole("log", {
      name: `Conversation in ${groupTitle}`,
      exact: true,
    }),
  );
  await until("focus in Message after a click", () => focused(message(page)));
  await visible(
    page.getByRole("button", { name: "Mention a participant", exact: true }),
  );
  await none(
    "an AI choice in a group (narrow)",
    page.getByRole("button", { name: /for this chat/ }),
  );
  await fits(page, "a group chat (narrow)");
  await screenshot(page, shots, "explorer-group-narrow");
  const participants = page
    .getByRole("region", { name: groupTitle, exact: true })
    .getByRole("button", {
      name: `${groupTitle} 2 bots Chat actions`,
      exact: true,
    });
  await checkDetails(
    page,
    participants,
    groupTitle,
    "the group participants (narrow)",
    { fits, axe },
  );
  // A phone shows every suggestion for a leading @ within the screen.
  await message(page).pressSequentially("@");
  const narrowSuggested = await visible(
    page.getByRole("listbox", { name: "Participants", exact: true }),
  );
  // The chat may still slide in after its details; `inView` waits for that.
  await kit.inView(page, "a leading @ (narrow)", {
    "the participant suggestions": narrowSuggested,
  });
  const box = await narrowSuggested.boundingBox();
  // Not squeezed: at least the first option shows whole inside the list.
  const first = await narrowSuggested.getByRole("option").first().boundingBox();
  check(
    box !== null &&
      first !== null &&
      first.height > 0 &&
      first.x >= box.x - 1 &&
      first.y >= box.y - 1 &&
      first.x + first.width <= box.x + box.width + 1 &&
      first.y + first.height <= box.y + box.height + 1,
    "the participant suggestions do not show their first option whole",
  );
  await fits(page, "the participant suggestions (narrow)");
  await axe(page, "the participant suggestions (narrow)");
  await message(page).press("Escape");
  await gone(narrowSuggested);
  await message(page).fill("");
  // Several named one after another, each completed from the suggestions,
  // in their order; "@all" after them adds no one twice.
  await message(page).pressSequentially(`@${OTHER} @cr`);
  const next = await visible(
    page.getByRole("listbox", { name: "Participants", exact: true }),
  );
  // The lead's suggestion says it leads.
  check(
    (await next.getByRole("option").allTextContents()).join("|") ===
      `${LEAD} (lead)`,
    "typing a second mention did not suggest croffle alone",
  );
  await message(page).press("Enter");
  await gone(next);
  check(
    (await message(page).inputValue()) === `@${OTHER} @${LEAD} `,
    "Enter on a second suggestion did not complete @croffle",
  );
  const bothWord = `${ROLL_CALL}both${tag}`;
  await message(page).pressSequentially(`@all ${bothWord}`);
  await gone(page.getByRole("listbox", { name: "Participants", exact: true }));
  await fits(page, "a draft to several participants (narrow)");
  await message(page).press("Enter");
  const leadBoth = await oneReply(page, LEAD, bothWord, "the lead (narrow)");
  const otherBoth = await oneReply(page, OTHER, bothWord, "Scout (narrow)");
  check(
    leadBoth.includes(`${LEAD}: ${bothWord}`) &&
      otherBoth.includes(`${OTHER}: ${bothWord}`),
    "a message to several was not answered by each as itself (narrow)",
  );
  const sentBoth = replies(page, "You", bothWord);
  await visible(sentBoth.getByText(`To ${OTHER}, ${LEAD}`, { exact: true }));
  check(
    (await sentBoth.locator(".mention-highlight").allTextContents()).join(
      "|",
    ) === `@${OTHER}|@${LEAD}|@all`,
    "the sent message does not mark each of its leading mentions",
  );
  await (
    await visible(replies(page, OTHER, bothWord))
  ).scrollIntoViewIfNeeded();
  await fits(page, "a group chat answered by several (narrow)");
  await screenshot(page, shots, "explorer-group-all-narrow");
  log("explorer: several mentions answered by each (narrow)");
  await back.click();
  await until("focus back on the group's row", () =>
    focused(selectedRow(page).first()),
  );
  await groupRow.press("Shift+F10");
  const quick = await visible(
    page.getByRole("menu", { name: "Quick actions", exact: true }),
  );
  await until("focus in the quick actions", () =>
    quick.evaluate((menu) => menu.contains(menu.ownerDocument.activeElement)),
  );
  await page.keyboard.press("Escape");
  await gone(quick);
  await until("focus back on the row after its quick actions", () =>
    focused(groupRow),
  );
  await expand(travel);
  await expand(ideas);

  // The keyboard: Ctrl+X cuts the focused chat, Ctrl+V on itself is
  // refused and keeps it cut, and Escape lets it go. The tree keys still
  // work meanwhile, and Ctrl+V on the folder it is in takes it out, on a
  // chat puts it below that chat, in the same folder, and on another folder
  // puts it in.
  const packing = chatRow("Packing list");
  await packing.focus();
  await page.keyboard.press("Control+x");
  await until("the cut chat to be marked", () => marked(packing, "source"));
  await axe(page, "the chat explorer with a chat cut (narrow)");
  await page.keyboard.press("Control+v");
  await announced(page, "Can't move Packing list here.");
  check(
    await marked(packing, "source"),
    "a refused paste let go of the cut chat",
  );
  await page.keyboard.press("Escape");
  await announced(page, "Move canceled.");
  await until("Escape to let go of the cut chat", async () => {
    return !(await marked(packing, "source"));
  });
  await visible(explorer(page));
  check(await focused(packing), "Escape took focus off the cut chat");
  await page.keyboard.press("Control+x");
  await until("the chat to be cut again", () => marked(packing, "source"));
  await page.keyboard.press("ArrowLeft");
  await until("focus on Travel", () => focused(travel));
  await page.keyboard.press("Control+v");
  await announced(page, "Moved Packing list below Travel.");
  await none(
    "the pasted chat still in Travel",
    row(travelContents, "Packing list"),
  );
  await visible(packing);
  await packing.focus();
  await page.keyboard.press("Control+x");
  await until("the loose chat to be cut", () => marked(packing, "source"));
  await chatRow("Trip plans").focus();
  await page.keyboard.press("Control+v");
  await announced(page, "Moved Packing list below Trip plans.");
  await visible(row(ideasContents, "Packing list"));
  await packing.focus();
  await page.keyboard.press("Control+x");
  await until("the chat to be cut in Ideas", () => marked(packing, "source"));
  await travel.focus();
  await page.keyboard.press("Control+v");
  await announced(page, "Moved Packing list into Travel.");
  await visible(row(travelContents, "Packing list"));
  await none("a cut mark after a paste", nav.locator('[data-source="true"]'));
  log("explorer: Ctrl+X and Ctrl+V move a chat; Escape keeps it");

  // The list actions share the title row; New chat floats above the tabs.
  const main = page.getByRole("navigation", { name: "Main", exact: true });
  const newChat = nav.getByRole("button", { name: "New chat", exact: true });
  const heading = await boxOf(
    nav.getByRole("heading", { name: "Chats", exact: true }),
    "Chats",
  );
  const middle = heading.y + heading.height / 2;
  let right = heading.x + heading.width;
  const actions = ["Organize", "New bot", "New folder", "Chat list options"];
  for (const name of actions) {
    const action = await boxOf(
      nav.getByRole("button", { name, exact: true }),
      name,
    );
    check(
      action.x >= right &&
        action.y <= middle &&
        action.y + action.height >= middle &&
        action.x + action.width <= NARROW.width,
      `${name} overlaps or leaves the Chats title row`,
    );
    right = action.x + action.width;
  }
  const floating = await boxOf(newChat, "New chat (narrow)");
  const tabs = await boxOf(main, "Main navigation");
  const bottomGap = tabs.y - floating.y - floating.height;
  const rightGap = NARROW.width - floating.x - floating.width;
  check(
    bottomGap > 0 &&
      bottomGap < floating.height &&
      rightGap > 0 &&
      rightGap < floating.height,
    "New chat is not clear of the tabs at the bottom right of Chats",
  );

  // A finger: a quick swipe over a row scrolls the list between the
  // pinned search field and the main navigation, never dragging the row.
  const tripRow = row(ideasContents, "Trip plans").first();
  const finger = await touchscreen(page);
  try {
    await finger.down(tripRow);
    const before = await listScroll(tripRow);
    const searchBefore = await boxOf(search, "Search chats before a swipe");
    const { x, y } = finger.where();
    await finger.slide({ x, y: before === 0 ? y - 160 : y + 160 }, 6);
    await finger.up();
    await pause(500);
    if (before !== null) {
      check(
        (await listScroll(tripRow)) !== before,
        "a quick swipe over a row did not scroll the list",
      );
      const searchAfter = await boxOf(search, "Search chats after a swipe");
      const barAfter = await boxOf(main, "Main navigation after a swipe");
      check(
        Math.abs(barAfter.y - tabs.y) <= 1 &&
          barAfter.y >= searchAfter.y + searchAfter.height,
        "Main navigation moved with the chat list or overlapped search",
      );
      const after = await boxOf(newChat, "New chat after a swipe");
      check(
        Math.abs(after.y - floating.y) <= 1,
        "New chat moved with the scrolling list",
      );
      await kit.inView(page, "after scrolling Chats", { Navigation: main });
      check(
        Math.abs(searchAfter.y - searchBefore.y) <= 1,
        `Search chats moved from ${searchBefore.y} to ${searchAfter.y} ` +
          "when the list scrolled",
      );
      check(
        searchAfter.y >= 0 &&
          searchAfter.y + searchAfter.height <=
            (page.viewportSize() ?? NARROW).height,
        "Search chats scrolled out of view with the list",
      );
      check(
        await search.evaluate((field) => {
          const { left, top, width, height } = field.getBoundingClientRect();
          const hit = field.ownerDocument.elementFromPoint(
            left + width / 2,
            top + height / 2,
          );
          return hit !== null && (hit === field || field.contains(hit));
        }),
        "the scrolled list covers Search chats",
      );
    }
    await visible(explorer(page));
    await visible(tripRow);
    await none("drag marks after a swipe", nav.locator('[data-source="true"]'));

    // Organize has its own button here. A tap on it only asks, and one
    // elsewhere takes that back.
    const organizeButton = nav.getByRole("button", {
      name: "Organize",
      exact: true,
    });
    const confirmButton = nav.getByRole("button", {
      name: "Confirm organize",
      exact: true,
    });
    const closed = await boxOf(organizeButton, "Organize (narrow)");
    await finger.down(organizeButton);
    await finger.up();
    await visible(confirmButton);
    await visible(nav.getByRole("button", { name: "New bot", exact: true }));
    await visible(nav.getByRole("button", { name: "New folder", exact: true }));
    await visible(
      nav.getByRole("button", { name: "Chat list options", exact: true }),
    );
    await grownLeft(confirmButton, closed);
    await fits(page, "the question before Organize (narrow)");
    await axe(page, "the question before Organize (narrow)");
    await screenshot(page, shots, "explorer-organize-confirm-narrow");
    await finger.down(search);
    await finger.up();
    await gone(confirmButton);
    await visible(organizeButton);

    // A long press opens the chat's menu, small tremors included; moving on
    // closes it and carries the chat onto Travel.
    await finger.down(tripRow);
    await pause(150);
    const { x: startX, y: startY } = finger.where();
    await finger.slide({ x: startX + 3, y: startY + 2 }, 1);
    await pause(450);
    await visible(
      page.getByRole("menu", { name: "Quick actions", exact: true }),
    );
    await until("Travel to take the lifted chat", async () => {
      if (await marked(travel, "drop")) {
        return true;
      }
      await finger.slide(await center(travel), 8);
      return false;
    });
    await screenshot(page, shots, "explorer-drag-narrow");
    await finger.up();
  } finally {
    await finger.close();
  }
  await announced(page, "Moved Trip plans into Travel.");
  await none(
    "the dropped chat still in Ideas",
    row(ideasContents, "Trip plans"),
  );
  // With Ideas closed, Trip plans shows in Travel only if it is there.
  await collapse(ideas);
  await visible(row(travelContents, "Trip plans"));
  await pause(500);
  await none(
    "the menu of a row that was dragged",
    page.getByRole("menu", { name: "Quick actions", exact: true }),
  );
  check(
    (await explorer(page).isVisible()) && !(await back.isVisible()),
    "a touch drag opened a chat",
  );
  log(
    "explorer: a swipe scrolls under a pinned search; a long press and drag " +
      "moves a chat",
  );

  // A new chat on a phone: its draft takes the list's place, whole on the
  // screen, and Back to chats leaves it; its first message makes the chat.
  // The group chat is still the open one behind the list, so the draft is
  // to both its bots until Scout is unchecked and the choice confirmed.
  await openDraft(page, "a new chat (narrow)", BOTH);
  await visible(back);
  await fits(page, "the draft of a new chat (narrow)");
  const draftControls = {
    "the message field": message(page),
    Send: page.getByRole("button", { name: "Send message" }),
  };
  await kit.inView(page, "a group draft on a phone", draftControls);
  await checkNewChatLayout(page);
  await axe(page, "the draft of a new chat (narrow)");
  await screenshot(page, shots, "explorer-draft-narrow");
  const narrowChoices = await openRecipients(page);
  await bothChosen(narrowChoices);
  const narrowBotSearch = narrowChoices.getByRole("searchbox", {
    name: "Search friends and bots",
    exact: true,
  });
  const editControls = {
    Recipients: narrowChoices,
    Search: narrowBotSearch,
    Cancel: narrowChoices.getByRole("button", { name: "Cancel", exact: true }),
    Write: writeMessage(narrowChoices),
  };
  await sheetDocked(page, narrowChoices);
  await kit.inView(page, "choosing recipients on a phone", editControls);
  const searchBox = await boxOf(narrowBotSearch, "the bot search (narrow)");
  await narrowBotSearch.fill(OTHER);
  await visible(botChoice(narrowChoices, OTHER, true));
  await sameBox(narrowBotSearch, searchBox, "searching for a bot on a phone");
  await narrowBotSearch.fill("no such bot");
  await visible(
    narrowChoices.getByText("No matching friends or bots", { exact: true }),
  );
  await sameBox(
    narrowBotSearch,
    searchBox,
    "searching with no match on a phone",
  );
  await narrowBotSearch.fill("");
  await bothChosen(narrowChoices);
  await botChoice(narrowChoices, OTHER, true).click();
  await visible(botChoice(narrowChoices, OTHER, false));
  await sameBox(narrowBotSearch, searchBox, "removing a bot on a phone");
  await botChoice(narrowChoices, OTHER, false).click();
  await bothChosen(narrowChoices);
  await sameBox(narrowBotSearch, searchBox, "adding a bot on a phone");
  await fits(page, "the recipients of a new chat (narrow)");
  await axe(page, "the recipients of a new chat (narrow)");
  await screenshot(page, shots, "explorer-recipients-narrow");
  const touch = await touchscreen(page);
  try {
    await page.setViewportSize({ width: 320, height: 568 });
    await sheetDocked(page, narrowChoices);
    await fits(page, "the recipients of a new chat (320px)");
    await kit.inView(
      page,
      "choosing recipients by touch (320px)",
      editControls,
    );
    await touch.down(editControls.Cancel);
    await touch.up();
    await gone(narrowChoices);
    await visible(recipient(page, BOTH));
    const reopenedChoices = await openRecipients(page);
    await bothChosen(reopenedChoices);
    await sheetDocked(page, reopenedChoices);
    await touch.down(botChoice(reopenedChoices, OTHER, true));
    await touch.up();
    await visible(botChoice(reopenedChoices, OTHER, false));
    await touch.down(writeMessage(reopenedChoices));
    await touch.up();
    await gone(reopenedChoices);
    await visible(recipient(page, LEAD));
    // Shrink the visible area after focusing, before a click can scroll
    // Send into view on our behalf.
    await message(page).focus();
    await page.setViewportSize({ width: 667, height: 240 });
    await page.evaluate(() => new Promise(globalThis.requestAnimationFrame));
    await kit.inView(page, "a draft above a phone keyboard", {
      ...draftControls,
      "the account and model": chatPicker(page),
    });
    await checkNewChatLayout(page, true);
    await screenshot(page, shots, "explorer-draft-short");
  } finally {
    await page.setViewportSize(NARROW);
    await touch.close();
  }
  const gear = fakeTitle("Gear list");
  await send(page, "Gear list");
  await opened(page, LEAD, gear, "a new chat (narrow)", false);
  await oneReply(page, LEAD, "Gear list", "a new chat (narrow)");
  await back.click();
  await until("focus on the new chat's row", () => focused(chatRow(gear)));
  log("explorer: a new chat on a phone, from its draft to its row");

  // A reload shows every move as the engine saved it, opening the chat
  // used last.
  await page.setViewportSize(DESKTOP);
  await page.reload();
  await visible(explorer(page));
  await opened(page, LEAD, gear, "after a reload");
  await expand(travel);
  await visible(row(travelContents, "Trip plans"));
  await visible(row(travelContents, "Packing list"));
  await expand(chatRow(INVOICES.folder));
  await visible(row(filed, march));
  await visible(row(filed, april));
  await inOrder(
    page,
    // Organize put the folders first; new chats go above them.
    [gear, INVOICES.folder, "Travel", "Ideas", leadTitle, may, otherTitle],
    "after a reload",
  );
  await chatRow(leadTitle).click();
  await opened(page, LEAD, leadTitle, "the end of the explorer journey");
  log("explorer: every move was kept through a reload");
}
