/** Browser-only layout checks for an open, unsent private New chat draft. */
import assert from "node:assert/strict";

/** The side-by-side layout starts here (`lg` in tokens.css). */
const WIDE = 1024;
const MESSAGE = { name: "Message", exact: true };
const DRAFT = { name: "New chat", exact: true };
const FIRST = "**The first line stays here.**";
const MEDIUM = [
  FIRST,
  ...Array(7).fill("Another line of the first message."),
].join("\n");
const LONG = [
  FIRST,
  ...Array(70).fill("Another line of the first message."),
].join("\n");

const frames = (page) =>
  page.evaluate(
    () =>
      new Promise((resolve) => {
        globalThis.requestAnimationFrame(() =>
          globalThis.requestAnimationFrame(resolve),
        );
      }),
  );

/** Measured from the actual textarea, without scrolling any outer container. */
async function layout(field) {
  return field.evaluate((input) => {
    const form = input.closest("form");
    const pane = input.closest("section[aria-labelledby]");
    const send = form.querySelector('button[type="submit"]');
    const heading = pane.querySelector("h2");
    const mirror = input.parentElement.querySelector(
      '[data-slot="draft-backdrop"]',
    );
    const box = (element) => {
      const { x, y, width, height, bottom } = element.getBoundingClientRect();
      return { x, y, width, height, bottom };
    };
    const scrolls = [];
    for (let node = input.parentElement; node; node = node.parentElement) {
      if (
        /auto|scroll/u.test(globalThis.getComputedStyle(node).overflowY) &&
        node.scrollHeight > node.clientHeight + 1
      ) {
        scrolls.push(node.getAttribute("role") ?? node.tagName);
      }
    }
    const style = globalThis.getComputedStyle(input);
    const ink = mirror === null ? null : globalThis.getComputedStyle(mirror);
    return {
      field: box(input),
      wrapper: box(input.parentElement),
      maxHeight: parseFloat(style.maxHeight),
      heading: box(heading),
      send: box(send),
      form: box(form),
      pane: box(pane),
      scrolls,
      overflowing: input.scrollHeight > input.clientHeight + 1,
      scrollTop: input.scrollTop,
      focused: globalThis.document.activeElement === input,
      mirror:
        mirror === null
          ? null
          : {
              box: box(mirror),
              scrollTop: mirror.scrollTop,
              drawn: mirror.hasAttribute("data-drawn"),
              adrift: mirror.hasAttribute("data-adrift"),
              aligned: [
                "fontSize",
                "lineHeight",
                "paddingTop",
                "paddingBottom",
                "paddingLeft",
              ].every((key) => style[key] === ink[key]),
            },
    };
  });
}

/** `row`: the lowest panes keep the buttons beside a single line of text. */
function visibleLayout(now, stage, row) {
  assert(
    Math.abs(now.field.height - now.wrapper.height) <= 1,
    `${stage}: the textarea overflows its shrinking wrapper`,
  );
  assert(
    now.field.y >= now.pane.y,
    `${stage}: the first line is outside the pane`,
  );
  if (row) {
    assert(
      now.send.y < now.field.bottom && now.send.bottom > now.field.y,
      `${stage}: tools are not beside the text`,
    );
  } else {
    assert(
      now.send.y >= now.field.bottom - 1,
      `${stage}: tools are not below the text`,
    );
  }
  assert(
    now.form.bottom <= now.pane.bottom + 1,
    `${stage}: composer controls leave the pane`,
  );
  assert(
    now.field.bottom <= now.form.bottom + 1 &&
      now.send.bottom <= now.form.bottom + 1,
    `${stage}: text or Send overflows the constrained form`,
  );
  assert.deepEqual(
    now.scrolls,
    [],
    `${stage}: something other than text scrolls vertically`,
  );
}

/** A wide draft grows downward, one on a phone upward from the bottom. */
function anchored(before, after, stage) {
  assert(
    Math.abs(before.heading.y - after.heading.y) <= 1,
    `${stage}: the heading moved`,
  );
  if (after.pane.width < WIDE) {
    assert(
      Math.abs(before.form.bottom - after.form.bottom) <= 1 &&
        Math.abs(before.send.y - after.send.y) <= 1,
      `${stage}: the composer left the bottom`,
    );
    return;
  }
  assert(
    Math.abs(before.field.y - after.field.y) <= 1,
    `${stage}: the first line moved`,
  );
}

/**
 * Exercises desktop, phone and shortened/keyboard-sized panes, including
 * Markdown/caret alignment and an attachment. Never sends, and restores the
 * draft text and viewport. Requires an empty attachment strip at entry.
 */
export async function checkNewChatGrowth(page) {
  const draft = page.getByRole("region", DRAFT);
  const field = draft.getByRole("textbox", MESSAGE);
  await field.waitFor({ state: "visible" });
  const attachments = draft.getByRole("list", {
    name: "Attachments to send",
    exact: true,
  });
  assert.equal(
    await attachments.count(),
    0,
    "Run the layout check on a draft without attachments",
  );
  const viewport = page.viewportSize();
  const text = await field.inputValue();
  const selection = await field.evaluate((input) => ({
    start: input.selectionStart,
    end: input.selectionEnd,
    scrollTop: input.scrollTop,
  }));
  let remove;
  try {
    await page.evaluate(() =>
      globalThis.document.fonts.ready.then(() => undefined),
    );
    for (const { width, height, cap, full, row = false } of [
      { width: 1440, height: 960, cap: 384, full: true },
      { width: 390, height: 844, cap: 352, full: true },
      { width: 1440, height: 600, cap: 384, full: false },
      { width: 390, height: 568, cap: 352, full: false },
      { width: 390, height: 420, cap: 352, full: false },
      { width: 667, height: 240, cap: 44, full: true, row: true },
    ]) {
      const stage = `New chat ${width}x${height}`;
      await page.setViewportSize({ width, height });
      await field.fill(FIRST);
      await frames(page);
      const before = await layout(field);
      visibleLayout(before, stage, row);
      await field.fill(MEDIUM);
      await frames(page);
      const grown = await layout(field);
      visibleLayout(grown, stage, row);
      anchored(before, grown, stage);
      if (full && !row) {
        assert(
          grown.field.height > before.field.height + 1,
          `${stage}: text did not grow`,
        );
        if (width >= WIDE) {
          assert(
            grown.send.y > before.send.y + 1,
            `${stage}: Send did not lower`,
          );
        }
      }
      await field.fill(LONG);
      await frames(page);
      const capped = await layout(field);
      visibleLayout(capped, stage, row);
      anchored(before, capped, stage);
      assert(capped.overflowing, `${stage}: long text does not scroll`);
      assert.equal(
        capped.maxHeight,
        cap,
        `${stage}: a legacy field utility overrides the first-message cap`,
      );
      assert(
        capped.field.height <= cap + 1,
        `${stage}: textarea exceeds its cap`,
      );
      if (full) {
        assert(
          Math.abs(capped.field.height - cap) <= 1,
          `${stage}: unused maximum text room`,
        );
      } else {
        assert(
          capped.field.height < cap - 1,
          `${stage}: short viewport did not reduce text room`,
        );
      }
      assert(capped.focused, `${stage}: typing lost the native caret`);
      assert(
        capped.mirror?.drawn && !capped.mirror.adrift && capped.mirror.aligned,
        `${stage}: Markdown is not aligned with the caret`,
      );
      assert(
        Math.abs(capped.mirror.box.y - capped.field.y) <= 1,
        `${stage}: backdrop left the first line`,
      );
      assert(
        Math.abs(capped.mirror.box.height - capped.field.height) <= 1,
        `${stage}: backdrop height differs`,
      );
      await field.evaluate((input) => {
        input.scrollTop = input.scrollHeight;
      });
      await frames(page);
      const scrolled = await layout(field);
      anchored(capped, scrolled, stage);
      assert(scrolled.scrollTop > 0, `${stage}: textarea did not scroll`);
      assert(
        Math.abs(scrolled.mirror.scrollTop - scrolled.scrollTop) <= 1,
        `${stage}: Markdown did not follow text scroll`,
      );
      await field.fill("");
      await field.pressSequentially("/");
      const suggestions = draft.getByRole("listbox", {
        name: "Commands",
        exact: true,
      });
      await suggestions.waitFor({ state: "visible" });
      const suggested = await suggestions.boundingBox();
      const pane = (await layout(field)).pane;
      assert(
        suggested &&
          suggested.y >= pane.y - 1 &&
          suggested.y + suggested.height <= pane.bottom + 1,
        `${stage}: suggestions leave the pane`,
      );
      await field.press("Escape");
      if (width < 1024) {
        const picker = draft.locator(".composer-account-anchor > button");
        if (await picker.count()) {
          await picker.click();
          const menu = draft.locator(".composer-account-popover");
          await menu.waitFor({ state: "visible" });
          const offered = await menu.boundingBox();
          assert(
            offered &&
              offered.y >= pane.y - 1 &&
              offered.y + offered.height <= pane.bottom + 1,
            `${stage}: the model menu leaves the pane`,
          );
          await picker.press("Escape");
          await menu.waitFor({ state: "hidden" });
        }
      }
    }

    const chooser = draft.locator('input[type="file"]');
    if (await chooser.count()) {
      assert.notEqual(
        await chooser.getAttribute("accept"),
        "image/*",
        "Attachment layout check needs a file-capable engine",
      );
      await page.setViewportSize({ width: 390, height: 568 });
      await field.fill(LONG);
      await frames(page);
      const before = await layout(field);
      await chooser.setInputFiles({
        name: "new-chat-layout.txt",
        mimeType: "text/plain",
        buffer: Buffer.from("Attachment layout check.\n"),
      });
      remove = draft.getByRole("button", {
        name: "Remove new-chat-layout.txt",
        exact: true,
      });
      await remove.waitFor({ state: "visible" });
      await frames(page);
      const attached = await layout(field);
      visibleLayout(attached, "New chat with an attachment");
      assert(
        attached.field.height < before.field.height,
        "Attachments did not reserve their own room",
      );
      await field.fill("/run harmless-layout-check");
      await frames(page);
      await draft
        .getByText(
          "A command takes no attachments. Remove them or the command.",
        )
        .waitFor({ state: "visible" });
      visibleLayout(await layout(field), "New chat with a composer message");
      await remove.click();
      remove = undefined;
    }
  } finally {
    if (remove && (await remove.isVisible())) await remove.click();
    if (viewport !== null) await page.setViewportSize(viewport);
    await field.fill(text);
    await frames(page);
    await field.evaluate((input, { start, end, scrollTop }) => {
      input.setSelectionRange(start, end);
      input.scrollTop = scrollTop;
    }, selection);
  }
}

/** The first send restores the ordinary, bottom-anchored 96px composer. */
export async function checkSentComposer(page) {
  const field = page.getByRole("textbox", MESSAGE);
  const form = page.getByRole("form", { name: /^Message /u });
  const text = await field.inputValue();
  const before = await form.boundingBox();
  try {
    await field.fill(LONG);
    await frames(page);
    const box = await field.boundingBox();
    const after = await form.boundingBox();
    assert(box && before && after, "The sent chat composer is not visible");
    assert(box.height <= 97, "The sent chat kept the larger New chat cap");
    assert(
      Math.abs(before.y + before.height - after.y - after.height) <= 1,
      "The ordinary composer's bottom moved while typing",
    );
    assert(
      await field.evaluate((input) => input.scrollHeight > input.clientHeight),
      "The ordinary composer does not scroll its long text",
    );
  } finally {
    await field.fill(text);
  }
}

/** Unsent phone drafts are docked at the bottom, as sent chats are. */
export async function checkNewChatLayout(page, row = false) {
  const field = page.getByRole("region", DRAFT).getByRole("textbox", MESSAGE);
  await frames(page);
  const now = await layout(field);
  visibleLayout(now, "New chat", row);
  assert(
    now.pane.bottom - now.form.bottom <= 24,
    "New chat: the composer is not at the bottom",
  );
}
