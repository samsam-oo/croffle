/** Tab roots never swipe to another tab; iOS detail panes still go back. */
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

import { chromium } from "playwright";

const PHONE = { width: 390, height: 844 };
const TABS = [
  ["Friends", "/chats/people"],
  ["Chats", "/chats"],
  ["Open Inbox", "/chats/inbox"],
  ["Settings", "/settings"],
];

function check(value, message) {
  if (!value) throw new Error(message);
}

const navigation = (page) =>
  page.getByRole("navigation", { name: "Main", exact: true });
const tab = (page, name) =>
  navigation(page).getByRole("button", { name, exact: true });

async function atRoot(page, root) {
  await page.waitForFunction(
    (wanted) =>
      globalThis.document.documentElement.hasAttribute(
        "data-croffle-tab-root",
      ) === wanted,
    root,
  );
}

/** Waits until the pane `selector` has slid in. */
async function atRest(page, selector) {
  await page.waitForFunction((wanted) => {
    const pane = globalThis.document.querySelector(wanted);
    return pane !== null && Math.abs(pane.getBoundingClientRect().left) < 1;
  }, selector);
}

/**
 * Real Chromium touch input, not synthetic DOM events. The finger moves on in
 * its own time: one that waited for a busy page to answer each event would
 * rest on it, which is a long press and no swipe.
 */
async function swipe(page, surface, moving) {
  await surface.waitFor({ state: "visible" });
  const box = await surface.boundingBox();
  if (box === null) throw new Error("the swipe surface has no box");
  const width = page.viewportSize()?.width ?? PHONE.width;
  const y = Math.min(box.y + box.height / 2, PHONE.height - 100);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setTouchEmulationEnabled", {
    enabled: true,
    maxTouchPoints: 1,
  });
  const send = (type, touchPoints) =>
    cdp.send("Input.dispatchTouchEvent", { type, touchPoints });
  try {
    const sent = [send("touchStart", [{ x: 5, y }])];
    for (let step = 1; step <= 8; step += 1) {
      await sleep(20);
      sent.push(send("touchMove", [{ x: 5 + ((width - 25) * step) / 8, y }]));
    }
    await Promise.all(sent);
    await moving();
  } finally {
    await send("touchEnd", []);
    await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: false });
    await cdp.detach();
  }
}

/**
 * Runs on a paired app with a saved chat, or the fixture preview. Platform
 * markers exercise only the web layer: they do not emulate native OS Back.
 */
export async function checkTabBackSwipes(page, { log = () => undefined } = {}) {
  const viewport = page.viewportSize();
  const markers = await page.evaluate(() => ({
    ios: globalThis.document.documentElement.dataset.croffleIos,
    android: globalThis.document.documentElement.dataset.croffleAndroid,
  }));
  await page.setViewportSize(PHONE);
  const back = page.getByRole("button", { name: "Back to chats", exact: true });
  if (await back.isVisible()) await back.click();
  await navigation(page).waitFor({ state: "visible" });
  try {
    for (const platform of ["web", "ios", "android"]) {
      await page.evaluate((kind) => {
        const root = globalThis.document.documentElement;
        delete root.dataset.croffleIos;
        delete root.dataset.croffleAndroid;
        if (kind === "ios") root.dataset.croffleIos = "true";
        if (kind === "android") root.dataset.croffleAndroid = "true";
      }, platform);
      for (const [name, path] of TABS) {
        await tab(page, name).click();
        await atRoot(page, true);
        await page.waitForFunction(
          () => globalThis.document.querySelector("[data-edge-back]") === null,
        );
        const surface =
          name === "Settings"
            ? page.getByRole("region", { name: "Settings", exact: true })
            : name === "Chats"
              ? page
                  .locator('[data-slot="workspace-list"] [tabindex="-1"]')
                  .first()
              : page.getByRole("main");
        const before = await page.evaluate(() => ({
          path: globalThis.location.pathname,
          entries: globalThis.history.length,
        }));
        check(before.path === path, `${platform}: ${name} did not open`);
        await swipe(page, surface, async () => {
          check(
            (await page.locator("[data-edge-back]").count()) === 0,
            `${platform}: ${name} followed a back swipe`,
          );
        });
        check(
          await page.evaluate(
            ({ path: expected, entries }) =>
              globalThis.location.pathname === expected &&
              globalThis.history.length === entries,
            before,
          ),
          `${platform}: ${name} traversed history after a back swipe`,
        );
        check(
          (await tab(page, name).getAttribute("aria-current")) === "page",
          `${platform}: ${name} lost its current tab`,
        );
      }
      log(`${platform}: all four tab roots ignore app-owned back swipes`);
    }

    await page.evaluate(() => {
      delete globalThis.document.documentElement.dataset.croffleAndroid;
      globalThis.document.documentElement.dataset.croffleIos = "true";
    });
    const settings = page.getByRole("region", {
      name: "Settings",
      exact: true,
    });
    await settings
      .getByRole("button", { name: "General", exact: true })
      .click();
    await atRoot(page, false);
    const detail = settings.locator('[data-slot="settings-detail"]');
    await atRest(page, '[data-slot="settings-detail"]');
    await swipe(page, detail, async () => {
      check(
        (await detail.getAttribute("data-edge-back")) !== null,
        "the iOS Settings detail no longer follows a back swipe",
      );
    });
    await atRoot(page, true);
    check(
      new URL(page.url()).pathname === "/settings",
      "Settings did not return to its list",
    );
    await settings
      .getByRole("button", { name: "General", exact: true })
      .click();
    await settings
      .getByRole("button", { name: "Back to settings", exact: true })
      .click();
    await atRoot(page, true);

    // A page opened from a page of Settings goes back to that one first.
    await settings
      .getByRole("button", { name: "Integrations", exact: true })
      .click();
    await atRest(page, '[data-slot="settings-detail"]');
    const add = settings.getByRole("button", {
      name: "Add server",
      exact: true,
    });
    await add.click();
    await atRest(page, '[data-slot="settings-detail-page"]');
    const over = settings.locator('[data-slot="settings-detail-page"]');
    await swipe(page, over, async () => {
      check(
        (await over.getAttribute("data-edge-back")) !== null &&
          (await detail.getAttribute("data-edge-back")) === null,
        "a page over a Settings page does not follow a back swipe alone",
      );
    });
    await over.waitFor({ state: "detached" });
    await add.waitFor();
    check(
      new URL(page.url()).pathname === "/settings/integrations",
      "a back swipe did not return to the page below",
    );
    await swipe(page, detail, async () => {
      check(
        (await detail.getAttribute("data-edge-back")) !== null,
        "a Settings page under another no longer follows a back swipe",
      );
    });
    await atRoot(page, true);

    await tab(page, "Chats").click();
    const list = page.getByRole("navigation", { name: "Chats", exact: true });
    const selected = list.locator(
      'button[data-tree-row][aria-current="true"]:visible',
    );
    const row =
      (await selected.count()) === 1
        ? selected
        : list
            .locator("button[data-tree-row]:not([aria-expanded]):visible")
            .first();
    await row.click();
    await atRoot(page, false);
    const chatPath = new URL(page.url()).pathname;
    check(/^\/chats\/\d+$/u.test(chatPath), "a saved chat did not open");
    const chat = page.getByRole("main");
    await atRest(page, "main");
    await swipe(page, chat, async () => {
      check(
        (await chat.getAttribute("data-edge-back")) !== null,
        "the iOS chat no longer follows a back swipe",
      );
    });
    await atRoot(page, true);
    await row.click();
    await page
      .getByRole("button", { name: "Back to chats", exact: true })
      .click();
    await atRoot(page, true);
    log(
      "iOS chats, Settings details and the pages over them keep their swipe and explicit Back",
    );
  } finally {
    await page.evaluate(({ ios, android }) => {
      const root = globalThis.document.documentElement;
      delete root.dataset.croffleIos;
      delete root.dataset.croffleAndroid;
      if (ios !== undefined) root.dataset.croffleIos = ios;
      if (android !== undefined) root.dataset.croffleAndroid = android;
    }, markers);
    if (viewport !== null) await page.setViewportSize(viewport);
  }
}

// A quick preview-only smoke, requiring no engine, credentials or native SDK.
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const url = new URL(process.argv[2]);
  check(
    url.hash === "#design-preview-app",
    "pass the development fixture preview URL",
  );
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: PHONE, locale: "en-US" });
    page.setDefaultTimeout(5000);
    page.setDefaultNavigationTimeout(10000);
    await page.goto(url.href);
    await page
      .getByRole("button", { name: "Dismiss banner", exact: true })
      .click();
    await checkTabBackSwipes(page, {
      log: (message) => process.stdout.write(`${message}\n`),
    });
  } finally {
    await browser.close();
  }
}
