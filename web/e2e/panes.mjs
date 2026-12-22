/** The resizable bot list of the wide workspace: two columns, no third. */

export const PANE_WIDTHS_ENTRY = "croffle.pane-widths";
const NARROW = { width: 390, height: 844 };

/** Whether `raw` holds only `roster` in positive whole px. */
export function validPaneEntry(raw) {
  try {
    const value = JSON.parse(raw);
    return (
      !Array.isArray(value) &&
      Object.keys(value ?? {}).join() === "roster" &&
      Number.isSafeInteger(value.roster) &&
      value.roster > 0
    );
  } catch {
    return false;
  }
}

/**
 * In the page: the widths of the bot list and the chat, and of anything
 * right of the chat; with `want`, whether each width in it is met within
 * 1px and the chat ends the workspace.
 */
function panes(want) {
  const handle = globalThis.document.querySelector(
    '[role="separator"][aria-label="Resize bot list"]',
  );
  const main = handle?.parentElement?.querySelector(":scope > main");
  if (!main) {
    return want ? false : null;
  }
  const grid = handle.parentElement.getBoundingClientRect();
  const chat = main.getBoundingClientRect();
  const now = {
    roster: chat.left - grid.left,
    chat: chat.width,
    beside: grid.right - chat.right,
  };
  if (!want) {
    return now;
  }
  return Object.entries({ beside: 0, ...want }).every(
    ([key, width]) => Math.abs(now[key] - width) <= 1,
  );
}

/**
 * Resizes the bot list of `page` (the wide workspace with a bot and no
 * saved width) by keyboard and drag, checks what is saved and kept, that
 * the chat takes all the room beside it, and that the width an earlier
 * version saved for its screen panel is ignored; then puts the bot list
 * back on its default, leaving nothing saved.
 */
export async function checkPaneResize(
  page,
  { stage, ready = async () => undefined, log = () => undefined },
) {
  const desktop = page.viewportSize();
  const separators = page.getByRole("separator", { name: /^Resize / });
  const roster = page.getByRole("separator", {
    name: "Resize bot list",
    exact: true,
  });
  const shown = async () => {
    await ready();
    await roster.waitFor();
    if ((await separators.count()) !== 1) {
      throw new Error(`${stage}: more than the bot list can be resized`);
    }
  };
  const settle = (want, what) =>
    page.waitForFunction(panes, want).catch((error) => {
      throw new Error(`${stage}: ${what}: ${error.message}`);
    });
  const measure = () => page.evaluate(panes, null);
  const assertSaved = async (width, what) => {
    const raw = await page.evaluate(
      (entry) => globalThis.localStorage.getItem(entry),
      PANE_WIDTHS_ENTRY,
    );
    const same =
      raw === null || width === null
        ? raw === width
        : validPaneEntry(raw) && Math.abs(JSON.parse(raw).roster - width) <= 1;
    if (!same) {
      throw new Error(`${stage}: ${what}: saved ${String(raw)}`);
    }
  };
  const drag = async (dx) => {
    const box = await roster.boundingBox();
    const x = Math.round(box.x + box.width / 2);
    const y = Math.round(box.y + box.height / 2);
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y, { steps: 6 });
    await page.mouse.up();
  };
  const chatMin = await page.evaluate(
    () =>
      23 *
      Number.parseFloat(
        globalThis.getComputedStyle(globalThis.document.documentElement)
          .fontSize,
      ),
  );

  await shown();
  await assertSaved(null, "before resizing");
  const { roster: initial } = await measure();
  await settle({ roster: initial }, "the default layout");
  await roster.click();
  await assertSaved(null, "a plain click");

  // Right widens the bot list, Home narrows it to its minimum, End leaves
  // the chat its minimum, and a drag to the left narrows it.
  await roster.press("ArrowRight");
  await settle({ roster: initial + 16 }, "Right");
  const min = Number(await roster.getAttribute("aria-valuemin"));
  await roster.press("Home");
  await settle({ roster: min }, "Home");
  await drag(40);
  await settle({ roster: min + 40 }, "dragged right");
  await roster.press("End");
  await settle({ chat: chatMin }, "End");
  const { roster: widest } = await measure();
  await drag(-32);
  const chosen = Math.round(widest) - 32;
  await settle({ roster: chosen }, "dragged left");
  await assertSaved(chosen, "after resizing");
  log(`${stage}: the bot list resized by keyboard and drag`);

  await page.reload();
  await shown();
  await settle({ roster: chosen }, "after a reload");

  // Too narrow for the chosen width, the chat keeps its minimum; a narrow
  // screen shows one pane at a time, without a separator. Neither saves
  // anything.
  await page.setViewportSize({ ...desktop, width: 1040 });
  await settle({ chat: chatMin }, "squeezed");
  await page.setViewportSize(NARROW);
  await roster.waitFor({ state: "hidden" });
  await page.setViewportSize(desktop);
  await shown();
  await settle({ roster: chosen }, "wide again");
  await assertSaved(chosen, "after a reload and window resizes");
  log(`${stage}: the bot list's width kept through a reload and resizes`);

  // A browser that used the former screen panel still has its width saved.
  await page.evaluate(
    ([entry, value]) => globalThis.localStorage.setItem(entry, value),
    [PANE_WIDTHS_ENTRY, JSON.stringify({ roster: min + 40, screen: 400 })],
  );
  await page.reload();
  await shown();
  await settle({ roster: min + 40 }, "with a former screen width saved");
  await roster.press("ArrowRight");
  await settle({ roster: min + 56 }, "Right after a former screen width");
  await assertSaved(min + 56, "after a former screen width");

  await roster.dblclick();
  await settle({ roster: initial }, "reset");
  await assertSaved(null, "reset");
}
