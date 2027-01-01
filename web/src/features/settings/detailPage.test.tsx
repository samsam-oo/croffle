import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { PaletteIcon, PlugIcon } from "lucide-react";
import { useRef, useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { findPage, pageBack, queryPage } from "../../test/settings";
import { useRouteParam } from "../shell/navigation";
import {
  Button,
  DetailFooter,
  DetailPage,
  DialogExit,
  Input,
  SettingsPage,
  SettingsShell,
} from "../../ui";

const SECTIONS = [
  { id: "list", title: "Things", group: "", icon: PlugIcon, items: [] },
  { id: "other", title: "Other", group: "", icon: PaletteIcon, items: [] },
];

/** A list with one thing, whose page has a field and a page of its own. */
function Things({ local = false }: { readonly local?: boolean }) {
  const opener = useRef<HTMLButtonElement>(null);
  const more = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [deeper, setDeeper] = useState(false);
  const [text, setText] = useState("");
  return (
    <SettingsPage title="Things">
      <Button
        ref={opener}
        onClick={() => {
          setText("");
          setOpen(true);
        }}
      >
        First thing
      </Button>
      <DialogExit>
        {open ? (
          <DetailPage
            title="First"
            local={local}
            returnFocus={opener}
            dirty={text !== ""}
            onClose={() => {
              setOpen(false);
            }}
          >
            <Input
              aria-label="Name"
              value={text}
              onChange={(event) => {
                setText(event.target.value);
              }}
            />
            <Button
              ref={more}
              onClick={() => {
                setDeeper(true);
              }}
            >
              More
            </Button>
            {text === "" ? null : (
              <DetailFooter>
                <Button
                  onClick={() => {
                    setText("");
                  }}
                >
                  Save
                </Button>
              </DetailFooter>
            )}
            <DialogExit>
              {deeper ? (
                <DetailPage
                  title="Second"
                  local
                  returnFocus={more}
                  onClose={() => {
                    setDeeper(false);
                  }}
                >
                  <p>Even more.</p>
                </DetailPage>
              ) : null}
            </DialogExit>
          </DetailPage>
        ) : null}
      </DialogExit>
    </SettingsPage>
  );
}

/** The app hears Back wherever its address is read. */
function Address() {
  return <p>{useRouteParam("settings")}</p>;
}

function open(local = false) {
  return {
    user: userEvent.setup(),
    ...render(
      <SettingsShell inline sections={SECTIONS}>
        {(id) =>
          id === "list" ? (
            <Things local={local} />
          ) : (
            <SettingsPage title="Other" description="Something else.">
              {null}
            </SettingsPage>
          )
        }
      </SettingsShell>,
    ),
  };
}

function stubPhone() {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: false,
    media,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

/** Presses the browser's Back; it answers later. */
async function browserBack() {
  await act(async () => {
    window.history.back();
    await new Promise((resolve) => {
      setTimeout(resolve, 50);
    });
  });
}

const press = (name: string) => screen.getByRole("button", { name });

beforeEach(() => {
  window.history.replaceState(null, "", "/settings");
});

describe("a page over a page of Settings", () => {
  it("covers it, closes level by level, and returns the focus each time", async () => {
    const { user } = open();
    const list = screen.getByRole("region", { name: "Things" });
    const opener = press("First thing");
    await user.click(opener);
    const first = await findPage("First");
    expect(first).toContainElement(document.activeElement as HTMLElement);
    // What is beneath is there as it was, but not to be reached.
    expect(list).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "First thing" })).toBeNull();

    const more = press("More");
    await user.click(more);
    await findPage("Second");
    expect(queryPage("First")).toBeNull();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(queryPage("Second")).toBeNull();
      expect(more).toHaveFocus();
    });
    await user.click(pageBack());
    await waitFor(() => {
      expect(queryPage("First")).toBeNull();
      expect(opener).toHaveFocus();
    });
    expect(screen.getByRole("region", { name: "Things" })).toBe(list);
  });

  it("asks before its way back, Escape or the rail drops what is not saved", async () => {
    const { user } = open();
    await user.click(press("First thing"));
    await findPage("First");
    const field = screen.getByRole("textbox", { name: "Name" });
    await user.type(field, "New");
    for (const leave of [
      () => user.click(pageBack()),
      () => user.keyboard("{Escape}"),
      () => user.click(press("Other")),
    ]) {
      await leave();
      await user.click(
        await screen.findByRole("button", { name: "Keep editing" }),
      );
      expect(await findPage("First")).toContainElement(field);
      expect(field).toHaveValue("New");
      act(() => {
        field.focus();
      });
    }
    await user.click(press("Other"));
    await user.click(await screen.findByRole("button", { name: "Discard" }));
    expect(await screen.findByText("Something else.")).toBeVisible();
    expect(field).not.toBeInTheDocument();
  });

  it("leaves without a question once there is nothing to lose", async () => {
    const { user } = open();
    await user.click(press("First thing"));
    await findPage("First");
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    await user.type(screen.getByRole("textbox", { name: "Name" }), "New");
    await user.click(press("Save"));
    await user.click(pageBack());
    await waitFor(() => {
      expect(queryPage("First")).toBeNull();
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps the browser from closing the tab only with unsaved changes", async () => {
    const { user } = open();
    await user.click(press("First thing"));
    await findPage("First");
    const held = () =>
      !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    expect(held()).toBe(false);
    await user.type(screen.getByRole("textbox", { name: "Name" }), "New");
    expect(held()).toBe(true);
    await user.click(press("Save"));
    expect(held()).toBe(false);
  });

  it("is closed alone by Back on a phone where the address does not name it", async () => {
    stubPhone();
    window.history.pushState(null, "", "/settings/things");
    render(<Address />);
    const { user } = open(true);
    await user.click(screen.getByRole("button", { name: "Things" }));
    await user.click(press("First thing"));
    await findPage("First");
    await user.type(screen.getByRole("textbox", { name: "Name" }), "New");
    const address = window.location.pathname;
    await browserBack();
    await user.click(
      await screen.findByRole("button", { name: "Keep editing" }),
    );
    expect(await findPage("First")).toBeInTheDocument();
    await browserBack();
    await user.click(await screen.findByRole("button", { name: "Discard" }));
    await waitFor(() => {
      expect(queryPage("First")).toBeNull();
    });
    expect(window.location.pathname).toBe(address);
    expect(press("First thing")).toBeVisible();
  });
});

describe("the same outside Settings", () => {
  it("is a drawer whose footer stays below what scrolls", async () => {
    const user = userEvent.setup();
    render(<Things />);
    await user.click(press("First thing"));
    const drawer = await screen.findByRole("dialog", { name: "First" });
    await user.type(within(drawer).getByRole("textbox"), "New");
    const save = within(drawer).getByRole("button", { name: "Save" });
    expect(save.closest('[data-slot="dialog-body"]')).toBeNull();
    await user.click(within(drawer).getByRole("button", { name: "Close" }));
    await user.click(
      await screen.findByRole("button", { name: "Keep editing" }),
    );
    await user.click(save);
    await user.click(within(drawer).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(drawer).not.toBeInTheDocument();
      expect(press("First thing")).toHaveFocus();
    });
  });

  it("fills a phone, where Back closes it and leaves the address", async () => {
    stubPhone();
    window.history.pushState(null, "", "/chats/5");
    render(<Address />);
    const user = userEvent.setup();
    render(<Things />);
    await user.click(press("First thing"));
    const drawer = await screen.findByRole("dialog", { name: "First" });
    await browserBack();
    await waitFor(() => {
      expect(drawer).not.toBeInTheDocument();
      expect(press("First thing")).toHaveFocus();
    });
    expect(window.location.pathname).toBe("/chats/5");
    await browserBack();
    expect(window.location.pathname).toBe("/settings");
  });
});
