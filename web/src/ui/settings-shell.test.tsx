import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BotIcon, PaletteIcon, UsersIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import {
  Button,
  Dialog,
  DialogTrigger,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsShell,
  Switch,
  type SettingsShellSection,
  type SettingsShellSubpage,
} from "./index";

const SECTIONS: readonly SettingsShellSection[] = [
  {
    id: "appearance",
    title: "Appearance",
    group: "General",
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
    <SettingsPage title="Appearance" description="How croffle looks.">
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

function Harness() {
  return (
    <Dialog defaultOpen>
      <SettingsShell sections={SECTIONS}>
        {(id) => (id === "accounts" ? <AccountsPage /> : <AppearancePage />)}
      </SettingsShell>
    </Dialog>
  );
}

const BOTS: readonly SettingsShellSubpage[] = [
  { id: 1, title: "Ada (1)" },
  { id: 2, title: "Ada (2)" },
  { id: 3, title: "Grace" },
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
}: {
  readonly bots?: readonly SettingsShellSubpage[];
}) {
  const sections: readonly SettingsShellSection[] = [
    ...SECTIONS,
    {
      id: "bot-settings",
      title: "Bot settings",
      group: "Intelligence",
      icon: BotIcon,
      items: [{ id: "order", title: "Model order" }],
      subpages: {
        label: "Bots",
        empty: "No bots yet.",
        preferredId: 2,
        entries: bots,
      },
    },
  ];
  return (
    <Dialog defaultOpen>
      <SettingsShell sections={sections}>
        {(id, subpageId) =>
          id === "bot-settings" ? (
            <BotPage id={subpageId} />
          ) : (
            <AppearancePage />
          )
        }
      </SettingsShell>
    </Dialog>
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

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeVisible();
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
    expect(screen.getByRole("dialog")).toBeVisible();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("leaves Escape to fields that handle it", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(screen.getByRole("button", { name: "AI Accounts" }));
    await user.click(await screen.findByRole("textbox", { name: "New name" }));
    await user.keyboard("{Escape}");

    expect(screen.getByRole("dialog")).toBeVisible();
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
    render(
      <Dialog>
        <DialogTrigger asChild>
          <Button>Open settings</Button>
        </DialogTrigger>
        <SettingsShell sections={SECTIONS}>
          {(id) => (id === "accounts" ? <AccountsPage /> : <AppearancePage />)}
        </SettingsShell>
      </Dialog>,
    );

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
      <Dialog defaultOpen>
        <SettingsShell
          sections={SECTIONS}
          place={{ section, subpage: null }}
          onPlaceChange={vi.fn()}
        >
          {(id) => <Page id={id} />}
        </SettingsShell>
      </Dialog>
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
});

describe("SettingsShell subpages", () => {
  it("lists them under a closed disclosure that opens no page", async () => {
    const user = userEvent.setup();
    render(<BotsHarness />);
    const disclosure = screen.getByRole("button", { name: "Bot settings" });
    expect(disclosure).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("list", { name: "Bots" })).toBeNull();

    await user.click(disclosure);

    expect(disclosure).toHaveAttribute("aria-expanded", "true");
    expect(disclosure).not.toHaveAttribute("aria-current");
    const bots = within(screen.getByRole("list", { name: "Bots" }));
    expect(bots.getByRole("button", { name: "Ada (1)" })).toBeVisible();
    expect(bots.getByRole("button", { name: "Ada (2)" })).toBeVisible();
    expect(bots.getByRole("button", { name: "Grace" })).toBeVisible();
    expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
  });

  it("switches bots in one mounted page and keeps it when closed", async () => {
    botPageMounted.mockClear();
    const user = userEvent.setup();
    render(<BotsHarness />);
    await user.click(screen.getByRole("button", { name: "Bot settings" }));
    const bots = within(screen.getByRole("list", { name: "Bots" }));

    await user.click(bots.getByRole("button", { name: "Ada (2)" }));
    expect(screen.getByRole("region", { name: "Bot 2" })).toBeVisible();
    const grace = bots.getByRole("button", { name: "Grace" });
    await user.click(grace);

    expect(screen.getByRole("region", { name: "Bot 3" })).toBeVisible();
    expect(grace).toHaveAttribute("aria-current", "page");
    expect(botPageMounted).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "Bot settings" }));
    expect(screen.getByRole("region", { name: "Bot 3" })).toBeVisible();
  });

  it("never shows another bot when the chosen one is removed", async () => {
    const user = userEvent.setup();
    const { rerender } = render(<BotsHarness />);
    await user.click(screen.getByRole("button", { name: "Bot settings" }));
    await user.click(screen.getByRole("button", { name: "Grace" }));

    rerender(<BotsHarness bots={BOTS.slice(0, 2)} />);

    expect(screen.queryByRole("region", { name: /^Bot / })).toBeNull();
    expect(screen.getByText("This page is no longer available.")).toBeVisible();

    rerender(<BotsHarness bots={[]} />);
    expect(screen.getAllByText("No bots yet.")).toHaveLength(2);
    expect(screen.queryByRole("list", { name: "Bots" })).toBeNull();
  });

  it("opens the preferred bot from search and keeps its list open", async () => {
    const user = userEvent.setup();
    render(<BotsHarness />);
    const field = screen.getByRole("searchbox", { name: "Search settings" });

    await user.type(field, "model order");
    await user.click(screen.getByRole("button", { name: "Model order" }));
    expect(screen.getByRole("region", { name: "Bot 2" })).toBeVisible();

    await user.clear(field);
    expect(
      screen.getByRole("button", { name: "Bot settings" }),
    ).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("button", { name: "Ada (2)" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("reveals the list when the section itself is searched", async () => {
    const user = userEvent.setup();
    render(<BotsHarness />);
    const field = screen.getByRole("searchbox", { name: "Search settings" });

    await user.type(field, "bot settings");
    await user.click(screen.getByRole("button", { name: "Bot settings" }));

    expect(field).toHaveValue("");
    const bots = within(screen.getByRole("list", { name: "Bots" }));
    expect(bots.getByRole("button", { name: "Ada (1)" })).toHaveFocus();
    expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
  });

  it("moves through the list with the arrow keys", async () => {
    const user = userEvent.setup();
    render(<BotsHarness />);
    const disclosure = screen.getByRole("button", { name: "Bot settings" });
    disclosure.focus();

    await user.keyboard("{ArrowRight}");
    expect(disclosure).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{ArrowRight}{ArrowDown}{ArrowDown}");
    expect(screen.getByRole("button", { name: "Grace" })).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(disclosure).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(disclosure).toHaveAttribute("aria-expanded", "false");
  });

  it("returns a phone to the open list and the bot used", async () => {
    stubPhone();
    const user = userEvent.setup();
    render(<BotsHarness />);
    await user.click(screen.getByRole("button", { name: "Bot settings" }));
    const grace = screen.getByRole("button", { name: "Grace" });

    await user.click(grace);
    expect(screen.getByRole("heading", { name: "Bot 3" })).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Back to settings" }));

    expect(grace).toHaveFocus();
    expect(
      screen.getByRole("button", { name: "Bot settings" }),
    ).toHaveAttribute("aria-expanded", "true");
  });
});
