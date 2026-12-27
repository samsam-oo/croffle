import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { clickInWebKit, openOptions, pickOption } from "../test/select";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  SettingsSelect,
  type SettingsSelectProps,
} from "./index";

type Options = SettingsSelectProps["options"];

/** Disabled ones both between the others and last. */
const OPTIONS: Options = [
  { value: "", label: "Auto" },
  { value: 1, label: "Research", disabled: true },
  { value: 2, label: "Rover" },
  { value: 3, label: "Scout" },
  { value: 4, label: "Retired", disabled: true },
];

const onValueChange = vi.fn<(value: string) => void>();

/** A select named by its label, next to something else to press. */
function Field({ options = OPTIONS }: { readonly options?: Options }) {
  const [value, setValue] = useState("");
  return (
    <>
      <label htmlFor="bot">Bot</label>
      <SettingsSelect
        id="bot"
        value={value}
        options={options}
        onValueChange={(next) => {
          onValueChange(next);
          setValue(next);
        }}
      />
      <Button>Elsewhere</Button>
    </>
  );
}

function show() {
  onValueChange.mockClear();
  const { rerender } = render(<Field />);
  return {
    user: userEvent.setup(),
    /** The options as a later load finds them. */
    update: (options: Options) => {
      rerender(<Field options={options} />);
    },
  };
}

const field = () => screen.getByRole("combobox", { name: "Bot" });
const list = () => screen.queryByRole("listbox");

describe("SettingsSelect", () => {
  it("shows the picked option and marks only it in the list", async () => {
    const { user } = show();
    expect(field().textContent).toBe("Auto");
    expect(field()).toHaveAttribute("aria-expanded", "false");
    expect(list()).not.toBeInTheDocument();

    await pickOption(user, field(), "Scout");
    // A number comes back as text, like from a native select.
    expect(onValueChange).toHaveBeenCalledExactlyOnceWith("3");
    expect(list()).not.toBeInTheDocument();
    expect(field()).toHaveFocus();
    expect(field().textContent).toBe("Scout");
    expect(field()).toHaveAttribute("value", "3");

    const options = await openOptions(user, field());
    expect(options.map((option) => option.textContent)).toEqual(
      OPTIONS.map((option) => option.label),
    );
    expect(
      options.filter(
        (option) => option.getAttribute("aria-selected") === "true",
      ),
    ).toEqual([screen.getByRole("option", { name: "Scout" })]);
  });

  it("toggles shut from the value or its label without picking", async () => {
    const { user } = show();
    const label = screen.getByText("Bot");
    await user.click(label);
    expect(list()).toBeInTheDocument();
    await user.click(label);
    expect(list()).not.toBeInTheDocument();

    await openOptions(user, field());
    await user.keyboard("{ArrowDown}");
    clickInWebKit(within(field()).getByText("Auto"));
    expect(list()).not.toBeInTheDocument();
    expect(field()).toHaveFocus();
    expect(onValueChange).not.toHaveBeenCalled();

    clickInWebKit(field());
    expect(list()).toBeInTheDocument();
    clickInWebKit(within(screen.getByRole("listbox")).getByText("Scout"));
    expect(list()).not.toBeInTheDocument();
    expect(onValueChange).toHaveBeenCalledExactlyOnceWith("3");
  });

  it("does not activate a wrapping label from inside the list", async () => {
    const user = userEvent.setup();
    const pick = vi.fn();
    render(
      <label>
        Bot
        <SettingsSelect value="" options={OPTIONS} onValueChange={pick} />
      </label>,
    );
    const trigger = screen.getByRole("combobox");
    await user.click(trigger);
    await user.click(screen.getByText("Research"));
    expect(list()).toBeInTheDocument();
    await user.click(screen.getByRole("listbox"));
    expect(list()).toBeInTheDocument();
    await user.click(screen.getByText("Scout"));
    expect(list()).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
    expect(pick).toHaveBeenCalledExactlyOnceWith("3");
  });

  it.each([
    ["{ArrowDown}{Enter}", "2"],
    ["{ArrowDown}[Space]", "2"],
    ["{ArrowDown}{ArrowDown}{ArrowUp}{Enter}", "2"],
    ["{End}{Enter}", "3"],
    ["r{Enter}", "2"],
  ])("skips disabled options with the keys %s", async (keys, value) => {
    const { user } = show();
    await openOptions(user, field());
    await user.keyboard(keys);
    expect(onValueChange).toHaveBeenCalledExactlyOnceWith(value);
    expect(list()).not.toBeInTheDocument();
    expect(field()).toHaveFocus();
  });

  it("picks neither a disabled option nor the current one again", async () => {
    const { user } = show();
    await pickOption(user, field(), "Research");
    await pickOption(user, field(), "Auto");
    expect(onValueChange).not.toHaveBeenCalled();
    expect(field().textContent).toBe("Auto");
  });

  it("closes on Escape without picking or closing the dialog around it", async () => {
    onValueChange.mockClear();
    const user = userEvent.setup();
    render(
      <Dialog defaultOpen>
        <DialogContent>
          <DialogTitle>New bot</DialogTitle>
          <DialogDescription>Pick one.</DialogDescription>
          <Field />
        </DialogContent>
      </Dialog>,
    );
    field().focus();
    await user.keyboard("{Enter}");
    // Reachable for assistive technology, though the dialog hides the page.
    expect(
      within(screen.getByRole("listbox")).getAllByRole("option"),
    ).toHaveLength(OPTIONS.length);

    await user.keyboard("{ArrowDown}{Escape}");
    expect(list()).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(field()).toHaveFocus();
    expect(field().textContent).toBe("Auto");

    await pickOption(user, field(), "Rover");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(onValueChange).toHaveBeenCalledExactlyOnceWith("2");

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("closes without picking on a press outside or when the focus leaves", async () => {
    const { user } = show();
    await openOptions(user, field());
    await user.keyboard("{ArrowDown}");
    await user.click(screen.getByRole("button", { name: "Elsewhere" }));
    expect(list()).not.toBeInTheDocument();

    await openOptions(user, field());
    await user.keyboard("{ArrowDown}{Tab}");
    expect(list()).not.toBeInTheDocument();
    expect(onValueChange).not.toHaveBeenCalled();
  });

  it("offers options that arrive while it is open, and none that went away", async () => {
    const { user, update } = show();
    await openOptions(user, field());
    await user.keyboard("{End}");
    const left = OPTIONS.filter((option) => option.label !== "Scout");
    update([...left, { value: 5, label: "늦게 온 봇" }]);
    await user.keyboard("{Enter}");
    expect(onValueChange).not.toHaveBeenCalledWith("3");

    onValueChange.mockClear();
    await pickOption(user, field(), "늦게 온 봇");
    expect(onValueChange).toHaveBeenCalledExactlyOnceWith("5");
    expect(field().textContent).toBe("늦게 온 봇");
  });
});
