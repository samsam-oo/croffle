import type { UserEvent } from "@testing-library/user-event";

/**
 * Presses a button that asks before it acts (`ConfirmButton`), and then
 * confirms, later than the second click of a double click would.
 */
export async function pressTwice(
  user: Pick<UserEvent, "click">,
  button: HTMLElement,
): Promise<void> {
  await user.click(button);
  await new Promise((resolve) => {
    setTimeout(resolve, 260);
  });
  await user.click(button);
}
