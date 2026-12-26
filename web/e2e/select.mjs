/**
 * The app's selects as a user meets them: a `combobox` that shows the chosen
 * option and opens a `listbox` of options. Only one is open at a time, and
 * its options are there only while it is, so every reader here closes what
 * it opened.
 */

/** The label of the chosen option, which the closed select shows. */
export async function selectedLabel(select) {
  return (await select.textContent()) ?? "";
}

/** Opens `select` once it is enabled and returns its listbox, left open. */
export async function openOptions(select) {
  await select.click();
  const list = select.page().getByRole("listbox");
  await list.waitFor({ state: "visible" });
  return list;
}

/** Closes the open `list` of a select with Escape, choosing nothing. */
export async function closeOptions(list) {
  await list.page().keyboard.press("Escape");
  await list.waitFor({ state: "detached" });
}

/** The options of `select` in order, each `{ label, disabled }`. */
export async function readOptions(select) {
  const list = await openOptions(select);
  const options = await list.getByRole("option").evaluateAll((found) =>
    found.map((option) => ({
      label: option.textContent ?? "",
      disabled: option.getAttribute("aria-disabled") === "true",
    })),
  );
  await closeOptions(list);
  return options;
}

/** The labels of the enabled options of `select`, in order. */
export async function optionLabels(select) {
  return (await readOptions(select))
    .filter((option) => !option.disabled)
    .map((option) => option.label);
}

/**
 * Chooses the first option of `select` named exactly `name`, or matching it
 * when it is a RegExp, once it is offered and enabled.
 */
export async function pickOption(select, name) {
  const list = await openOptions(select);
  await list.getByRole("option", { name, exact: true }).first().click();
  await list.waitFor({ state: "detached" });
}
