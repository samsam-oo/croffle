import { act, fireEvent, waitFor, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

/** WebKit's default mouse action blurs the old control without focusing a button. */
export function clickInWebKit(target: Element) {
  fireEvent.pointerDown(target);
  if (fireEvent.mouseDown(target)) {
    act(() => {
      const focused = document.activeElement;
      if (focused instanceof HTMLElement) focused.blur();
    });
  }
  fireEvent.pointerUp(target);
  fireEvent.mouseUp(target);
  fireEvent.click(target, { detail: 1 });
}

/** Opens the list of the `SettingsSelect` button `trigger`, unless it is open. */
async function open(user: Pick<UserEvent, "click">, trigger: HTMLElement) {
  if (trigger.getAttribute("aria-expanded") !== "true") {
    await user.click(trigger);
  }
}

/** The open list of `trigger`; other lists on the page do not count. */
function listOf(trigger: HTMLElement): HTMLElement {
  const id = trigger.getAttribute("aria-controls");
  const list = id === null ? null : document.getElementById(id);
  if (list === null) {
    throw new Error("the select's list is not open");
  }
  return list;
}

/**
 * Opens the select `trigger` and returns its options in order, the disabled
 * ones too. The list stays open: pick from it, or close it with Escape.
 */
export async function openOptions(
  user: Pick<UserEvent, "click">,
  trigger: HTMLElement,
): Promise<HTMLElement[]> {
  await open(user, trigger);
  return waitFor(() => within(listOf(trigger)).getAllByRole("option"));
}

/**
 * Picks the option reading exactly `label` in the select `trigger`, as a
 * user would, waiting for it if the open list does not offer it yet.
 */
export async function pickOption(
  user: Pick<UserEvent, "click">,
  trigger: HTMLElement,
  label: string,
): Promise<void> {
  await open(user, trigger);
  const option = await waitFor(() =>
    within(listOf(trigger)).getByRole("option", { name: label }),
  );
  await user.click(option);
}
