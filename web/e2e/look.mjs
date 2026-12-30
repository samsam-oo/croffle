/** The look of a bot's drawn picture, chosen in its profile. */

/**
 * On `page`, whose open chat is with only the bot `name` that has no photo:
 * chooses a color and a personality with the mouse and a hat with the keyboard
 * in the bot's profile, saves, and expects both the profile and the chat's
 * header to show another picture; then sets the bot back to the picture of its
 * name.
 * Needs a browser: only there does the page render between the two phases of
 * a click, which once undid a choice before it was read.
 */
export async function checkBotLook(
  page,
  { name, check, visible, gone, until, axe, screenshot },
) {
  // Before the bot's name alone, after the title and bot of a titled chat.
  const opener = page.getByRole("button", {
    name: new RegExp(`Open profile for ${name}|${name}.* Open profile$`, "u"),
  });
  const profile = page.getByRole("dialog", { name: "Bot profile" });
  const editor = page.getByRole("dialog", { name: "Edit profile" });
  const save = editor.getByRole("button", { name: "Save changes" });
  /** The parts of the large picture, the only one there that moves. */
  const preview = () =>
    editor.locator("form [data-figure]").getAttribute("data-figure");
  const group = async (label) => {
    await editor.getByRole("tab", { name: label, exact: true }).click();
    return visible(editor.getByRole("radiogroup", { name: label }));
  };
  const edit = async () => {
    await opener.click();
    await visible(profile);
    await profile.getByRole("button", { name: "Edit profile" }).click();
    await visible(editor);
  };
  const close = async () => {
    await save.click();
    await visible(profile);
    await profile.getByRole("button", { name: "Close profile" }).click();
    await gone(profile);
  };

  /** The parts of the picture in the chat's header, once not `other`. */
  const inHeader = (stage, other) =>
    until(stage, async () => {
      const now = await opener
        .locator("[data-figure]")
        .getAttribute("data-figure");
      return now !== other && now;
    });

  const before = await inHeader("the bot's own picture in the chat's header");
  await edit();
  const own = await preview();
  // The name may already give one of two colors, not both.
  const colors = await group("Color");
  for (const label of ["Mint", "Berry"]) {
    const color = colors.getByRole("radio", { name: label, exact: true });
    await color.click();
    check(await color.isChecked(), `A click did not choose ${label}`);
    if ((await preview()) !== own) break;
  }
  const colored = await preview();
  check(colored !== own, "Another color did not change the picture");
  await axe(page, "the look in Edit profile");
  await screenshot(page, "profile-look");

  // The name may already give one of these as well.
  const tempers = await group("Personality");
  for (const label of ["Shy", "Lively"]) {
    const temper = tempers.getByRole("radio", { name: label, exact: true });
    await temper.click();
    check(await temper.isChecked(), `A click did not choose ${label}`);
    if ((await preview()) !== colored) break;
  }
  const minded = await preview();
  check(minded !== colored, "Another personality did not change the picture");
  await screenshot(page, "profile-personality");

  const hats = await group("Head");
  await hats.getByRole("radio", { name: "None", exact: true }).focus();
  await page.keyboard.press("ArrowRight");
  check(
    await hats.getByRole("radio", { name: "Chef hat" }).isChecked(),
    "An arrow key did not choose the next hat",
  );
  const dressed = await preview();
  check(dressed !== minded, "A hat did not change the picture");

  await close();
  const after = await inHeader("the new look in the chat's header", before);

  await edit();
  check((await preview()) === dressed, "The saved look was not kept");
  for (const [label, empty] of [
    ["Color", "Auto"],
    ["Personality", "Auto"],
    ["Head", "None"],
  ]) {
    const none = (await group(label)).getByRole("radio", { name: empty });
    await none.click();
    check(await none.isChecked(), `${label} did not go back to ${empty}`);
  }
  check((await preview()) === own, "The bot's own picture did not return");
  await close();
  check(
    (await inHeader("the look gone from the chat's header", after)) === before,
    "The chat's header does not show the bot's own picture again",
  );
}
