/** A wide, tall Markdown message and a small table in the real chat. */
export async function checkMarkdownTables(
  page,
  { chat, send, check, until, assertNoHorizontalOverflow },
) {
  const cells = Array.from(
    { length: 16 },
    (_, index) => `wide column ${index}`,
  );
  const rows = Array.from({ length: 60 }, (_, index) =>
    cells.map(() => `row ${index}`),
  );
  const markdown = [cells, cells.map(() => "-"), ...rows]
    .map((row) => `|${row.join("|")}|`)
    .join("\n");
  await send(page, `${markdown}\n\n|a|b|\n|-|-|\n|1|2|`);
  const tables = chat.getByRole("table");
  await until("both Markdown tables", async () => (await tables.count()) === 2);
  const viewport = tables.first().locator("..");
  const saved = page.viewportSize();
  try {
    for (const size of [saved, { width: 390, height: 844 }]) {
      await page.setViewportSize(size);
      await viewport.scrollIntoViewIfNeeded();
      const fits = await viewport.evaluate((element) => {
        element.scrollLeft = 0;
        element.scrollTop = 0;
        return (
          element.scrollWidth > element.clientWidth + 1 &&
          element.scrollHeight > element.clientHeight + 1 &&
          element.clientHeight <= Math.min(384, globalThis.innerHeight / 2) + 1
        );
      });
      check(fits, "the large table does not contain both overflow axes");
      const box = await viewport.boundingBox();
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await page.mouse.wheel(160, 160);
      await until("native two-axis table scrolling", () =>
        viewport.evaluate(
          (element) => element.scrollLeft > 1 && element.scrollTop > 1,
        ),
      );
      check(
        await tables.last().evaluate((table) => {
          const box = table.getBoundingClientRect();
          const parent = table.parentElement;
          return (
            Math.abs(parent.clientWidth - box.width) <= 1 &&
            Math.abs(parent.clientHeight - box.height) <= 1
          );
        }),
        "the small table acquired an oversized scroll box",
      );
      await assertNoHorizontalOverflow(
        page,
        `Markdown tables at ${size.width}px`,
      );
    }
    await page
      .context()
      .grantPermissions(["clipboard-read", "clipboard-write"]);
    const block = viewport.locator("..");
    await block
      .getByRole("button", { name: "Copy table", exact: true })
      .click();
    await until(
      "table copied after scrolling",
      async () => (await block.getByRole("status").textContent()) === "Copied.",
    );
    const text = [cells, ...rows].map((row) => row.join("\t")).join("\n");
    check(
      (await page.evaluate(() => navigator.clipboard.readText())) === text,
      "copying the scrolled table omitted offscreen cells",
    );
  } finally {
    await page.setViewportSize(saved);
  }
}
