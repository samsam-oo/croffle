import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BotIcon, PaletteIcon, UsersIcon } from "lucide-react";
import { useContext, useEffect, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  Button,
  Input,
  SettingsGroup,
  SettingsJumpContext,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsShell,
  Switch,
  type SettingsShellPlace,
  type SettingsShellSection,
  type SettingsShellSubpage,
} from "./index";
import { ACROSS, RETURNED, swipeFromEdge } from "../test/swipe";

const SECTIONS: readonly SettingsShellSection[] = [
  {
    id: "appearance",
    title: "Appearance",
    group: "",
    icon: PaletteIcon,
    items: [{ id: "theme", title: "Theme", keywords: "dark light" }],
  },
  {
    id: "accounts",
    title: "AI Accounts",
    group: "Intelligence",
    icon: UsersIcon,
    count: 2,
    items: [{ id: "accounts", title: "Accounts", keywords: "sign in" }],
  },
];

function AppearancePage() {
  return (
    <SettingsPage title="Appearance" description="How Croffle looks.">
      <SettingsSection title="Theme">
        <SettingsGroup>
          <SettingsRow
            id="theme"
            label="Dark theme"
            control={
              <Switch
                label="Dark theme"
                checked={false}
                onCheckedChange={vi.fn()}
              />
            }
          />
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}

/** Renders its accounts only after a load, like the real page. */
function AccountsPage() {
  const [loaded, setLoaded] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setLoaded(true);
    }, 10);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  return (
    <SettingsPage title="AI Accounts" description="Accounts for your bots.">
      {loaded ? (
        <SettingsSection id="accounts" title="Accounts">
          <SettingsGroup>
            <SettingsRow label="Work" control={<Button>Add account</Button>} />
            <SettingsRow
              label="Rename"
              control={<Input aria-label="New name" data-settings-escape="" />}
            />
          </SettingsGroup>
        </SettingsSection>
      ) : null}
    </SettingsPage>
  );
}

function Harness({ inline = false }: { readonly inline?: boolean }) {
  const [open, setOpen] = useState(true);
  return open ? (
    <SettingsShell
      sections={SECTIONS}
      inline={inline}
      onExit={() => {
        setOpen(false);
      }}
    >
      {(id) => (id === "accounts" ? <AccountsPage /> : <AppearancePage />)}
    </SettingsShell>
  ) : null;
}

function ReopeningHarness() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        Open settings
      </Button>
      {open ? (
        <SettingsShell
          sections={SECTIONS}
          onExit={() => {
            setOpen(false);
          }}
        >
          {(id) => (id === "accounts" ? <AccountsPage /> : <AppearancePage />)}
        </SettingsShell>
      ) : null}
    </>
  );
}

const BOTS: readonly SettingsShellSubpage[] = [
  { id: 1, title: "Ada (1)" },
  { id: 2, title: "Ada (2)" },
  { id: 3, title: "Grace" },
];

const MANY_BOTS: readonly SettingsShellSubpage[] = [
  ...BOTS,
  { id: 9, title: "Lin" },
  { id: 7, title: "Joy" },
  { id: 8, title: "Ken" },
  { id: 5, title: "Sam" },
  { id: 4, title: "Max" },
];

/** Counts how often a bot page mounts, to prove it is kept across bots. */
const botPageMounted = vi.fn();

function BotPage({ id }: { readonly id: number | undefined }) {
  useEffect(() => {
    botPageMounted();
  }, []);
  return (
    <SettingsPage title={`Bot ${String(id)}`} description="How a bot works.">
      <SettingsSection title="Model order">
        <SettingsGroup>
          <SettingsRow
            id="order"
            label="First model"
            control={<Button>Change</Button>}
          />
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}

function BotsHarness({
  bots = BOTS,
  preferredId = 2,
}: {
  readonly bots?: readonly SettingsShellSubpage[];
  readonly preferredId?: number;
}) {
  const sections: readonly SettingsShellSection[] = [
    ...SECTIONS,
    {
      id: "bot-settings",
      title: "Bots",
      group: "Bots",
      icon: BotIcon,
      items: [{ id: "order", title: "Model order" }],
      subpages: {
        label: "Bots",
        empty: "No bots yet.",
        preferredId,
        entries: bots,
      },
    },
  ];
  return (
    <>
      <SettingsShell sections={sections}>
        {(id, subpageId) =>
          id === "bot-settings" ? (
            <BotPage id={subpageId} />
          ) : (
            <AppearancePage />
          )
        }
      </SettingsShell>
    </>
  );
}

/** A phone-sized viewport: the `md` query never matches. */
function stubPhone() {
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: false,
    media,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

describe("SettingsShell", () => {
  it("opens on the first section with exact entry names", () => {
    render(<Harness />);

    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Appearance" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
    const accounts = screen.getByRole("button", { name: "AI Accounts" });
    expect(accounts).not.toHaveAttribute("aria-current");
    expect(accounts).toHaveAccessibleDescription("2");
  });

  it("jumps from search to a setting that renders later", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.type(
      screen.getByRole("searchbox", { name: "Search settings" }),
      "sign",
    );
    expect(screen.queryByRole("button", { name: "Appearance" })).toBeNull();
    const result = screen.getByRole("button", { name: "Accounts" });
    expect(result).toHaveAccessibleDescription("Intelligence › AI Accounts");
    await user.click(result);

    const add = await screen.findByRole("button", { name: "Add account" });
    expect(document.getElementById("accounts")).toHaveAttribute(
      "data-settings-highlight",
    );
    expect(add).toHaveFocus();
  });

  it("omits an empty group from headings and search descriptions", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const nav = within(
      screen.getByRole("navigation", { name: "Settings sections" }),
    );
    expect(nav.queryByRole("heading", { name: "" })).toBeNull();
    const field = screen.getByRole("searchbox");
    await user.type(field, "appearance");
    expect(
      screen.getByRole("button", { name: "Appearance" }),
    ).not.toHaveAccessibleDescription();
    await user.clear(field);
    await user.type(field, "theme");
    expect(
      screen.getByRole("button", { name: "Theme" }),
    ).toHaveAccessibleDescription("Appearance");
  });

  it("opens the first result on Enter", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.type(
      screen.getByRole("searchbox", { name: "Search settings" }),
      "dark{Enter}",
    );

    expect(document.getElementById("theme")).toHaveAttribute(
      "data-settings-highlight",
    );
    expect(screen.getByRole("switch", { name: "Dark theme" })).toHaveFocus();
  });

  it("says when nothing matches", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.type(
      screen.getByRole("searchbox", { name: "Search settings" }),
      "zzz",
    );

    expect(screen.getByText("No settings match “zzz”.")).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent("No results");
  });

  it("clears the search on Escape before closing", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const field = screen.getByRole("searchbox", { name: "Search settings" });

    await user.type(field, "theme");
    await user.keyboard("{Escape}");
    expect(field).toHaveValue("");
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
  });

  it.each([false, true])(
    "omits desktop exit controls in the inline tab (phone: %s)",
    async (phone) => {
      if (phone) stubPhone();
      const user = userEvent.setup();
      render(<Harness inline />);
      expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
      expect(
        screen.queryByRole("button", { name: "Return to chat" }),
      ).toBeNull();
      screen.getByRole("region", { name: "Settings" }).focus();
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
    },
  );

  it("closes a standalone phone screen with Escape from the list", async () => {
    stubPhone();
    const user = userEvent.setup();
    render(<Harness />);
    expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
    screen.getByRole("region", { name: "Settings" }).focus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("region", { name: "Settings" })).toBeNull();
  });

  it("opens an exact setting title before an earlier keyword match", async () => {
    const user = userEvent.setup();
    render(
      <SettingsShell
        sections={[
          {
            id: "appearance",
            title: "Appearance",
            group: "",
            icon: PaletteIcon,
            items: [{ id: "theme", title: "Theme", keywords: "accounts" }],
          },
          {
            id: "accounts",
            title: "AI Accounts",
            group: "Intelligence",
            icon: UsersIcon,
            items: [{ id: "accounts", title: "Accounts" }],
          },
        ]}
      >
        {(id) => (id === "accounts" ? <AccountsPage /> : <AppearancePage />)}
      </SettingsShell>,
    );
    await user.type(screen.getByRole("searchbox"), "accounts{Enter}");
    expect(
      await screen.findByRole("button", { name: "Add account" }),
    ).toHaveFocus();
  });

  it("leaves Escape to fields that handle it", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(screen.getByRole("button", { name: "AI Accounts" }));
    await user.click(await screen.findByRole("textbox", { name: "New name" }));
    await user.keyboard("{Escape}");

    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
  });

  it("focuses search on Ctrl+F", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(screen.getByRole("button", { name: "AI Accounts" }));
    await user.keyboard("{Control>}f{/Control}");

    expect(
      screen.getByRole("searchbox", { name: "Search settings" }),
    ).toHaveFocus();
  });

  it("starts fresh on every opening", async () => {
    const user = userEvent.setup();
    render(<ReopeningHarness />);

    await user.click(screen.getByRole("button", { name: "Open settings" }));
    await user.click(screen.getByRole("button", { name: "AI Accounts" }));
    await user.type(
      screen.getByRole("searchbox", { name: "Search settings" }),
      "zzz",
    );
    await user.click(screen.getByRole("button", { name: "Close" }));
    await user.click(screen.getByRole("button", { name: "Open settings" }));

    expect(
      screen.getByRole("searchbox", { name: "Search settings" }),
    ).toHaveValue("");
    expect(
      screen.getByRole("button", { name: "Back within settings" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Forward within settings" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Appearance" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("commits a field that Back leaves, and keeps the page mounted", async () => {
    const commit = vi.fn();
    const mounted = vi.fn();
    function Page({ id }: { readonly id: string }) {
      useEffect(() => {
        mounted();
      }, []);
      return (
        <SettingsPage title={id} description="A page with a field.">
          <SettingsSection title="Field">
            <SettingsGroup>
              <SettingsRow
                label="Name"
                control={<Input aria-label={`Name in ${id}`} onBlur={commit} />}
              />
            </SettingsGroup>
          </SettingsSection>
        </SettingsPage>
      );
    }
    const shell = (section: string) => (
      <>
        <SettingsShell
          sections={SECTIONS}
          place={{ section, subpage: null, item: null }}
          onPlaceChange={vi.fn()}
        >
          {(id) => <Page id={id} />}
        </SettingsShell>
      </>
    );
    const user = userEvent.setup();
    const { rerender } = render(shell("accounts"));
    await user.click(screen.getByRole("textbox", { name: "Name in accounts" }));
    expect(commit).not.toHaveBeenCalled();

    act(() => {
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(commit).toHaveBeenCalledTimes(1);

    rerender(shell("appearance"));
    expect(screen.getByRole("heading", { name: "appearance" })).toHaveFocus();
    expect(mounted).toHaveBeenCalledTimes(1);
  });

  it("moves the focus to what Back shows inside the same page", async () => {
    const shell = (detail: string | null) => (
      <>
        <SettingsShell
          sections={SECTIONS}
          place={{ section: "accounts", subpage: null, item: null }}
          onPlaceChange={vi.fn()}
        >
          {() => (
            <SettingsPage
              key={detail}
              title={detail ?? "All accounts"}
              description="An account, or all of them."
            >
              {detail === null ? null : <Input aria-label="Account name" />}
            </SettingsPage>
          )}
        </SettingsShell>
      </>
    );
    const user = userEvent.setup();
    const { rerender } = render(shell("First"));
    await user.click(screen.getByRole("textbox", { name: "Account name" }));

    act(() => {
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    rerender(shell(null));
    expect(screen.getByRole("heading", { name: "All accounts" })).toHaveFocus();
  });

  it("shows the list first on phones and returns to it", async () => {
    stubPhone();
    const user = userEvent.setup();
    render(<Harness />);

    const entry = screen.getByRole("button", { name: "AI Accounts" });
    expect(
      screen.getByRole("button", { name: "Appearance" }),
    ).not.toHaveAttribute("aria-current");

    await user.click(entry);
    expect(entry).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("heading", { name: "AI Accounts" })).toHaveFocus();

    await user.click(screen.getByRole("button", { name: "Back to settings" }));
    expect(entry).toHaveFocus();
    expect(entry).not.toHaveAttribute("aria-current");
  });

  it("starts a page at its top again when a phone reopens it", async () => {
    stubPhone();
    const user = userEvent.setup();
    render(<Harness />);
    const entry = screen.getByRole("button", { name: "Appearance" });
    await user.click(entry);
    const page = screen
      .getByRole("heading", { name: "Appearance" })
      .closest('[data-slot="settings-scroll"]');
    if (page === null) throw new Error("the page has no scroller");
    page.scrollTop = 300;

    await user.click(screen.getByRole("button", { name: "Back to settings" }));
    await user.click(entry);
    expect(page.scrollTop).toBe(0);
  });

  describe("in the iOS app", () => {
    beforeEach(() => {
      document.documentElement.dataset["croffleIos"] = "true";
      stubPhone();
    });

    afterEach(() => {
      delete document.documentElement.dataset["croffleIos"];
    });

    it.each([false, true])(
      "keeps the inline Settings tab in place with a split layout: %s",
      (split) => {
        vi.stubGlobal("matchMedia", (media: string) => ({
          matches: split && media === "(min-width: 48rem)",
          media,
          addEventListener: vi.fn(),
          removeEventListener: vi.fn(),
        }));
        const exit = vi.fn();
        render(
          <SettingsShell sections={SECTIONS} inline onExit={exit}>
            {(id) =>
              id === "accounts" ? <AccountsPage /> : <AppearancePage />
            }
          </SettingsShell>,
        );
        const tab = screen.getByRole("region", { name: "Settings" });
        swipeFromEdge(tab, ACROSS, () => {
          expect(tab).not.toHaveAttribute("data-edge-back");
        });
        expect(tab).toBeInTheDocument();
        expect(exit).not.toHaveBeenCalled();
      },
    );

    it("swipes from a page to the list but never leaves the Settings root", async () => {
      const user = userEvent.setup();
      render(<Harness />);
      const dialog = screen.getByRole("region", { name: "Settings" });
      const entry = screen.getByRole("button", { name: "AI Accounts" });
      const list = entry.closest<HTMLElement>('[data-slot="settings-rail"]');
      await user.click(entry);
      const page = screen
        .getByRole("heading", { name: "AI Accounts" })
        .closest<HTMLElement>('[data-slot="settings-detail"]');
      if (page === null) throw new Error("the page has no pane");

      swipeFromEdge(page, RETURNED);
      expect(entry).toHaveAttribute("aria-current", "page");
      swipeFromEdge(page, ACROSS);
      expect(entry).not.toHaveAttribute("aria-current");
      expect(entry).toHaveFocus();
      expect(page).toHaveClass("pane-away");
      expect(list?.style.transform).toBe("");

      swipeFromEdge(dialog, RETURNED);
      expect(dialog).toBeInTheDocument();
      swipeFromEdge(dialog, ACROSS);
      expect(dialog).toBeInTheDocument();
    });
  });
});

describe("SettingsShell settings in the place", () => {
  /** Longer than a jump waits for a page that does not say it is loading. */
  const LONG_MS = 25_000;

  afterEach(() => {
    vi.useRealTimers();
  });

  it("asks for the place of a result, and of the page chosen after it", async () => {
    const asked = vi.fn();
    function Placed() {
      const [place, setPlace] = useState<SettingsShellPlace | null>({
        section: "accounts",
        subpage: null,
        item: null,
      });
      return (
        <>
          <SettingsShell
            sections={SECTIONS}
            place={place}
            onPlaceChange={(next, mode) => {
              asked(next, mode);
              setPlace(next);
            }}
          >
            {(id) =>
              id === "accounts" ? <AccountsPage /> : <AppearancePage />
            }
          </SettingsShell>
        </>
      );
    }
    const user = userEvent.setup();
    render(<Placed />);
    const field = screen.getByRole("searchbox", { name: "Search settings" });
    await user.type(field, "dark{Enter}");
    expect(asked).toHaveBeenLastCalledWith(
      { section: "appearance", subpage: null, item: "theme" },
      "push",
    );
    const theme = document.getElementById("theme");
    expect(theme).toHaveAttribute("data-settings-highlight");

    await user.clear(field);
    await user.click(screen.getByRole("button", { name: "Appearance" }));
    expect(asked).toHaveBeenLastCalledWith(
      { section: "appearance", subpage: null, item: null },
      "push",
    );
    expect(asked).toHaveBeenCalledTimes(2);
    expect(theme).not.toHaveAttribute("data-settings-highlight");
  });

  it("names a setting opened on the page without moving to it", async () => {
    const asked = vi.fn();
    function Folds() {
      const jumps = useContext(SettingsJumpContext);
      return (
        <SettingsPage title="Appearance" description="A folded setting.">
          <SettingsSection id="fold" title="Fold">
            <Button>First control</Button>
            <Button
              onClick={() => {
                jumps?.name("fold");
              }}
            >
              Open
            </Button>
            <Button
              onClick={() => {
                jumps?.name(null);
              }}
            >
              Fold
            </Button>
          </SettingsSection>
        </SettingsPage>
      );
    }
    function Placed() {
      const [place, setPlace] = useState<SettingsShellPlace | null>({
        section: "appearance",
        subpage: null,
        item: null,
      });
      return (
        <>
          <SettingsShell
            sections={SECTIONS}
            place={place}
            onPlaceChange={(next, mode) => {
              asked(next?.item, mode);
              setPlace(next);
            }}
          >
            {() => <Folds />}
          </SettingsShell>
        </>
      );
    }
    const user = userEvent.setup();
    render(<Placed />);
    const press = (name: string) =>
      user.click(screen.getByRole("button", { name }));

    await press("Open");
    expect(screen.getByRole("button", { name: "Open" })).toHaveFocus();
    expect(document.getElementById("fold")).not.toHaveAttribute(
      "data-settings-highlight",
    );

    await press("Fold");
    expect(screen.getByRole("button", { name: "Fold" })).toHaveFocus();
    expect(asked.mock.calls).toEqual([
      ["fold", "push"],
      [null, "push"],
    ]);
  });

  it.each([
    ["taller than the page from its start", 900, "start"],
    [
      "too tall between the tabs and home indicator from its start",
      540,
      "start",
    ],
    ["that fits in the middle", 100, "center"],
  ])("shows a setting %s", (_, height, block) => {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(
      height,
    );
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(600);
    // jsdom has no layout, so it does not have this either.
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    try {
      const shell = (item: string | null) => (
        <>
          <SettingsShell
            sections={SECTIONS}
            place={{ section: "appearance", subpage: null, item }}
            onPlaceChange={vi.fn()}
          >
            {() => <AppearancePage />}
          </SettingsShell>
        </>
      );
      const { rerender } = render(shell(null));
      const page = screen
        .getByRole("region", { name: "Appearance" })
        .closest<HTMLElement>('[data-slot="settings-scroll"]');
      if (page === null) throw new Error("the page has no scroller");
      page.style.scrollPaddingTop = "48px";
      page.style.scrollPaddingBottom = "34px";
      rerender(shell("theme"));
      expect(scroll).toHaveBeenCalledWith(expect.objectContaining({ block }));
      expect(screen.getByRole("switch", { name: "Dark theme" })).toHaveFocus();
    } finally {
      Reflect.deleteProperty(Element.prototype, "scrollIntoView");
    }
  });

  it("waits for as long as the page it is on is still to come", () => {
    vi.useFakeTimers();
    const shell = (bots: readonly SettingsShellSubpage[]) => (
      <>
        <SettingsShell
          sections={[
            {
              id: "bot-settings",
              title: "Bots",
              group: "Bots",
              icon: BotIcon,
              items: [],
              subpages: {
                label: "Bots",
                empty: "No bots yet.",
                loading: bots.length === 0,
                entries: bots,
              },
            },
          ]}
          place={{ section: "bot-settings", subpage: 5, item: "order" }}
          onPlaceChange={vi.fn()}
        >
          {(_, subpageId) => <BotPage id={subpageId} />}
        </SettingsShell>
      </>
    );
    const { rerender } = render(shell([]));
    act(() => {
      vi.advanceTimersByTime(LONG_MS);
    });

    rerender(shell(MANY_BOTS));
    expect(screen.getByRole("region", { name: "Bot 5" })).toBeVisible();
    expect(
      screen.getByRole("combobox", { name: "Choose bot" }),
    ).toHaveTextContent("Sam");
    expect(document.getElementById("order")).toHaveAttribute(
      "data-settings-highlight",
    );
    expect(screen.getByRole("button", { name: "Change" })).toHaveFocus();
  });

  it("waits for as long as the setting says it is loading", async () => {
    vi.useFakeTimers();
    const shell = (busy: boolean) => (
      <>
        <SettingsShell
          sections={SECTIONS}
          place={{ section: "accounts", subpage: null, item: "accounts" }}
          onPlaceChange={vi.fn()}
        >
          {() => (
            <SettingsPage title="AI Accounts" description="Accounts.">
              <SettingsSection id="accounts" title="Accounts" busy={busy}>
                <SettingsGroup>
                  <SettingsRow label="Work" control={<Button>Add</Button>} />
                </SettingsGroup>
              </SettingsSection>
            </SettingsPage>
          )}
        </SettingsShell>
      </>
    );
    const { rerender } = render(shell(true));
    act(() => {
      vi.advanceTimersByTime(LONG_MS);
    });
    const accounts = document.getElementById("accounts");
    expect(accounts).not.toHaveAttribute("data-settings-highlight");

    rerender(shell(false));
    // The change reaches the shell in a microtask.
    await act(() => Promise.resolve());
    expect(accounts).toHaveAttribute("data-settings-highlight");
    expect(screen.getByRole("button", { name: "Add" })).toHaveFocus();
  });
});

describe("SettingsShell subpages", () => {
  it("has one bot-settings entry and four recent shortcuts in ranked order", () => {
    render(<BotsHarness bots={MANY_BOTS} />);
    expect(screen.getByRole("button", { name: "Bots" })).toBeVisible();
    const recent = within(screen.getByRole("list", { name: "Recent bots" }));
    expect(
      recent.getAllByRole("button").map((button) => button.textContent),
    ).toEqual(["Ada (1)", "Ada (2)", "Grace", "Lin"]);
    expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
  });

  it("switches bots in one mounted page, with recent shortcuts and the chooser", async () => {
    botPageMounted.mockClear();
    const user = userEvent.setup();
    render(<BotsHarness />);
    await user.click(screen.getByRole("button", { name: "Ada (2)" }));
    expect(screen.getByRole("region", { name: "Bot 2" })).toBeVisible();
    await user.click(screen.getByRole("combobox", { name: "Choose bot" }));
    await user.click(screen.getByRole("option", { name: "Grace" }));
    expect(screen.getByRole("region", { name: "Bot 3" })).toBeVisible();
    expect(botPageMounted).toHaveBeenCalledTimes(1);
  });

  it("opens a bot outside the recent shortcuts with the all-bots picker", async () => {
    const user = userEvent.setup();
    render(<BotsHarness bots={MANY_BOTS} />);
    await user.click(screen.getByRole("combobox", { name: "All bots" }));
    await user.click(screen.getByRole("option", { name: "Max" }));
    expect(screen.getByRole("region", { name: "Bot 4" })).toBeVisible();
  });

  it("never substitutes another bot when the chosen one is removed", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<BotsHarness />);
    await user.click(screen.getByRole("button", { name: "Grace" }));
    rerender(<BotsHarness bots={BOTS.slice(0, 2)} />);
    expect(screen.queryByRole("region", { name: /^Bot / })).toBeNull();
    expect(screen.getByText("This page is no longer available.")).toBeVisible();
    rerender(<BotsHarness bots={[]} />);
    expect(screen.getByText("No bots yet.")).toBeVisible();
  });

  it("searches all bots and opens the preferred bot for a setting", async () => {
    const user = userEvent.setup();
    render(<BotsHarness bots={MANY_BOTS} preferredId={5} />);
    const field = screen.getByRole("searchbox");
    await user.type(field, "Max{Enter}");
    expect(screen.getByRole("region", { name: "Bot 4" })).toBeVisible();
    await user.clear(field);
    await user.type(field, "model order{Enter}");
    expect(screen.getByRole("region", { name: "Bot 5" })).toBeVisible();
    expect(
      screen.getByRole("combobox", { name: "Choose bot" }),
    ).toHaveTextContent("Sam");
  });

  it("opens the preferred bot from the section result", async () => {
    const user = userEvent.setup();
    render(<BotsHarness />);
    await user.type(screen.getByRole("searchbox"), "bots{Enter}");
    expect(screen.getByRole("region", { name: "Bot 2" })).toBeVisible();
  });

  it("keeps an exact bot name ahead of an exact setting title", async () => {
    const user = userEvent.setup();
    render(<BotsHarness bots={[...BOTS, { id: 99, title: "Model order" }]} />);
    await user.type(screen.getByRole("searchbox"), "model order{Enter}");
    expect(screen.getByRole("region", { name: "Bot 99" })).toBeVisible();
    expect(screen.queryByRole("list", { name: "Recent bots" })).toBeNull();
    expect(
      screen.getByRole("button", { name: "Model order", current: true }),
    ).toHaveAttribute("aria-current", "true");
  });

  it.each([false, true])(
    "returns the current bot to its general page when reselected (phone: %s)",
    async (phone) => {
      if (phone) stubPhone();
      const asked = vi.fn();
      function CurrentBot() {
        const [place, setPlace] = useState<SettingsShellPlace | null>({
          section: "bot-settings",
          subpage: 2,
          item: "order",
        });
        return (
          <SettingsShell
            sections={[
              {
                id: "bot-settings",
                title: "Bots",
                group: "Bots",
                icon: BotIcon,
                items: [{ id: "order", title: "Model order" }],
                subpages: {
                  label: "Bots",
                  empty: "No bots yet.",
                  entries: BOTS,
                },
              },
            ]}
            place={place}
            onPlaceChange={(next, mode) => {
              asked(next, mode);
              setPlace(next);
            }}
          >
            {(_, id) => <BotPage id={id} />}
          </SettingsShell>
        );
      }
      const user = userEvent.setup();
      render(<CurrentBot />);
      const chooser = screen.getByRole("combobox", { name: "Choose bot" });
      expect(chooser).toHaveTextContent("Ada (2)");
      await user.click(chooser);
      if (phone) await user.keyboard("{Enter}");
      else await user.click(screen.getByRole("option", { name: "Ada (2)" }));
      expect(asked).toHaveBeenLastCalledWith(
        { section: "bot-settings", subpage: 2, item: null },
        "push",
      );
      expect(chooser).toHaveTextContent("Ada (2)");
      expect(document.getElementById("order")).not.toHaveAttribute(
        "data-settings-highlight",
      );
    },
  );

  it("returns a phone to its section entry after choosing a bot", async () => {
    stubPhone();
    const user = userEvent.setup();
    render(<BotsHarness bots={MANY_BOTS} />);
    await user.click(screen.getByRole("button", { name: "Bots" }));
    await user.click(screen.getByRole("combobox", { name: "Choose bot" }));
    await user.click(screen.getByRole("option", { name: "Max" }));
    expect(screen.getByRole("region", { name: "Bot 4" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back to settings" }));
    expect(screen.getByRole("button", { name: "Bots" })).toHaveFocus();
  });

  it("travels locally and drops forward destinations after a new choice", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    const previous = screen.getByRole("button", {
      name: "Back within settings",
    });
    const next = screen.getByRole("button", {
      name: "Forward within settings",
    });
    expect(previous).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "AI Accounts" }));
    await user.click(previous);
    expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
    expect(next).toBeEnabled();
    await user.click(next);
    expect(screen.getByRole("region", { name: "AI Accounts" })).toBeVisible();
    await user.click(previous);
    await user.type(screen.getByRole("searchbox"), "dark{Enter}");
    expect(next).toBeDisabled();
    expect(document.getElementById("theme")).toHaveAttribute(
      "data-settings-highlight",
    );
  });
});
