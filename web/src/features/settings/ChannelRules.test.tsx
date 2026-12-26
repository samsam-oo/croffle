import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { openOptions, pickOption } from "../../test/select";
import { SettingsPage } from "../../ui";
import {
  changed,
  duration,
  emojiName,
  emojiProblem,
  keywordsProblem,
  presetOf,
  PRESETS,
} from "./channelPresets";
import { ChannelRules } from "./ChannelRules";
import {
  closedConfig,
  defaultRules,
  newConfig,
  RequestError,
  type ChannelConfig,
  type Decision,
  type Incoming,
  type Rules,
} from "./channels";

const ROOM = "200000000000000001";
const OTHER_ROOM = "200000000000000002";
const USER = "300000000000000001";

type Test = (message: Incoming) => Promise<Decision>;

function answering(change: Partial<Rules> = {}): Rules {
  return { ...defaultRules(), receive_only: false, ...change };
}

function configOf(change: Partial<ChannelConfig> = {}): ChannelConfig {
  return {
    ...closedConfig("discord", "Team", 1),
    rooms: [ROOM, OTHER_ROOM],
    users: [USER],
    rules: answering(),
    ...change,
  };
}

/** Holds the config as the page does, and tells every reported change. */
function show(
  initial: ChannelConfig,
  options: {
    readonly test?: Test;
    readonly disabled?: boolean;
  } = {},
) {
  const saved = vi.fn<(config: ChannelConfig) => void>();
  function Page() {
    const [config, setConfig] = useState(initial);
    return (
      <SettingsPage title="Team" description="A connection">
        <ChannelRules
          config={config}
          onChange={(next) => {
            saved(next);
            setConfig(next);
          }}
          test={options.test}
          disabled={options.disabled ?? false}
        />
      </SettingsPage>
    );
  }
  render(<Page />);
  return { saved, user: userEvent.setup() };
}

const field = (name: string) => screen.getByRole("textbox", { name });
const select = (name: string) => screen.getByRole("combobox", { name });
const toggle = (name: string) => screen.getByRole("switch", { name });
const details = (name: string) => screen.getByRole("button", { name });

describe("ChannelRules", () => {
  it("offers where answers go only while the bot answers", async () => {
    const { saved, user } = show(configOf({ rules: defaultRules() }));
    // What is kept without an answer follows the same rules.
    expect(
      screen.getByText("Off. Keeps mentions as context only."),
    ).toBeVisible();
    expect(select("Preset")).toHaveValue("mention");
    expect(
      screen.queryByRole("combobox", { name: "Where to answer" }),
    ).toBeNull();
    await user.click(toggle("Answer automatically"));
    expect(saved.mock.lastCall?.[0].rules).toEqual(answering());
    expect(select("Where to answer")).toHaveValue("same");
  });

  it("sums up closed details and says what is answered", async () => {
    const rules = answering({ dm: true, keywords: ["help", "bug"] });
    const { user } = show(configOf({ rules }));
    expect(
      screen.getByText("Answers mentions, 2 keywords, and direct messages."),
    ).toBeVisible();
    expect(details("Keywords")).toHaveAccessibleDescription("2");
    expect(screen.queryByRole("textbox", { name: "Add a keyword" })).toBeNull();
    await user.click(details("Keywords"));
    expect(field("Add a keyword")).toBeVisible();
    await user.click(details("Keywords"));
    expect(details("Keywords")).toHaveAttribute("aria-expanded", "false");
  });

  it("opens the keywords for a preset that needs one, and leaves them open", async () => {
    const { user } = show(configOf());
    await pickOption(user, select("Preset"), "Keywords only");
    expect(screen.getByText(/Nothing starts an answer yet/u)).toBeVisible();
    await user.type(field("Add a keyword"), "help{Enter}");
    expect(screen.getByText("Answers 1 keyword.")).toBeVisible();
    expect(field("Add a keyword")).toHaveFocus();
  });

  it("applies a preset and keeps the keywords and reactions", async () => {
    const rules = answering({ keywords: ["help"], processing: "👀" });
    const { saved, user } = show(configOf({ rules }));
    await pickOption(user, select("Preset"), "Mention, then a thread");
    expect(saved.mock.lastCall?.[0].rules).toMatchObject({
      reply: "thread",
      threads: "after_mention",
      keywords: ["help"],
      processing: "👀",
    });
    await user.click(details("Triggers"));
    await user.click(toggle("Every channel message"));
    expect(select("Preset").textContent).toBe("Custom");
  });

  it("gives one channel its own rules and takes them back", async () => {
    const config = configOf();
    const { saved, user } = show(config);
    await pickOption(user, select("Rules for"), ROOM);
    expect(screen.queryByRole("combobox", { name: "Preset" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Set own rules" }));
    await user.click(details("Triggers"));
    await user.click(toggle("Mentions of the bot"));
    const last = saved.mock.lastCall?.[0];
    expect(last?.rules).toEqual(config.rules);
    expect(last?.overrides).toEqual({ [ROOM]: answering({ mention: false }) });
    // Direct messages belong to no channel.
    expect(
      screen.queryByRole("switch", { name: "Direct messages" }),
    ).toBeNull();

    await user.click(screen.getByRole("button", { name: "Remove own rules" }));
    expect(saved.mock.lastCall?.[0].overrides).toEqual({});
  });

  it("adds a keyword on Enter, explains a refused one, and removes it", async () => {
    const { saved, user } = show(configOf());
    await user.click(details("Keywords"));
    await user.type(field("Add a keyword"), " Help {Enter}");
    expect(saved.mock.lastCall?.[0].rules.keywords).toEqual(["Help"]);
    expect(field("Add a keyword")).toHaveValue("");

    await user.type(field("Add a keyword"), "help{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("listed twice");
    expect(field("Add a keyword")).toHaveValue("help");
    expect(saved).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("alert")).toBeNull();
    await user.click(
      screen.getByRole("button", { name: "Remove keyword Help" }),
    );
    expect(saved.mock.lastCall?.[0].rules.keywords).toEqual([]);
    expect(field("Add a keyword")).toHaveFocus();
  });

  it("does not switch the matching to one the keywords do not fit", async () => {
    const rules = answering({ keywords: ["what (now"] });
    const { saved, user } = show(configOf({ rules }));
    await user.click(details("Keywords"));
    const matching = select("A message matches when it");
    await pickOption(user, matching, "Matches a regular expression");
    expect(screen.getByRole("alert")).toHaveTextContent("Not changed.");
    expect(matching).toHaveValue("contains");
    expect(saved).not.toHaveBeenCalled();
  });

  it("offers each provider its own options and drops ones that clash", async () => {
    const rules = answering({ broadcast: true });
    const { saved, user } = show(configOf({ provider: "slack", rules }));
    await user.click(details("Reply details"));
    expect(toggle("Also show thread answers in the channel")).toBeChecked();
    await pickOption(user, select("Where to answer"), "In the channel");
    expect(saved.mock.lastCall?.[0].rules).toMatchObject({
      reply: "channel",
      broadcast: false,
    });
  });

  it.each(["discord", "slack"] as const)(
    "shows typing on %s until turned off, and leaves it off",
    async (provider) => {
      const config = configOf({
        provider,
        overrides: { [OTHER_ROOM]: answering({ keywords: ["help"] }) },
      });
      const { saved, user } = show(config);
      const last = () => saved.mock.lastCall?.[0];
      await user.click(details("Reply details"));
      expect(toggle("Show the bot typing")).toBeChecked();
      await user.click(toggle("Show the bot typing"));
      expect(last()).toEqual({
        ...config,
        rules: { ...config.rules, typing: false },
      });

      // Other choices for all channels do not turn it on again.
      await pickOption(user, select("Preset"), "Every message");
      await pickOption(user, select("Where to answer"), "In the channel");
      expect(last()?.rules).toMatchObject({
        all: true,
        reply: "channel",
        typing: false,
      });

      // A channel's own rules start from these; another's stay as they were.
      await pickOption(user, select("Rules for"), ROOM);
      await user.click(screen.getByRole("button", { name: "Set own rules" }));
      expect(last()?.overrides[ROOM]?.typing).toBe(false);
      expect(last()?.overrides[OTHER_ROOM]).toEqual(
        config.overrides[OTHER_ROOM],
      );

      await user.click(details("Reply details"));
      await user.click(toggle("Show the bot typing"));
      expect(last()?.overrides[ROOM]?.typing).toBe(true);
      expect(last()?.rules.typing).toBe(false);
    },
  );

  it("gives an open connection's channel its own rules by its ID", async () => {
    const config: ChannelConfig = {
      ...newConfig("discord", "Team", 1),
      blocked_rooms: [OTHER_ROOM],
    };
    const { saved, user } = show(config);
    expect(screen.queryByRole("combobox", { name: "Rules for" })).toBeNull();
    await user.click(details("Own rules for a channel"));

    await user.type(field("Channel ID"), "general{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "not a Discord channel ID",
    );
    await user.clear(field("Channel ID"));
    await user.type(field("Channel ID"), `${OTHER_ROOM}{Enter}`);
    expect(screen.getByRole("alert")).toHaveTextContent("blocked");
    await user.clear(field("Channel ID"));
    await user.type(field("Channel ID"), `${ROOM} ${USER}{Enter}`);
    expect(screen.getByRole("alert")).toHaveTextContent("one channel ID");
    expect(saved).not.toHaveBeenCalled();

    await user.clear(field("Channel ID"));
    await user.type(field("Channel ID"), `<#${ROOM}>{Enter}`);
    expect(saved.mock.lastCall?.[0]).toEqual({
      ...config,
      overrides: { [ROOM]: config.rules },
    });
    expect(select("Rules for")).toHaveValue(ROOM);
    await user.click(toggle("Answer automatically"));
    expect(saved.mock.lastCall?.[0].overrides[ROOM]?.receive_only).toBe(true);
    expect(saved.mock.lastCall?.[0].rules).toEqual(config.rules);

    // Taken by mistake, they can be set again at once.
    await user.click(screen.getByRole("button", { name: "Remove own rules" }));
    expect(saved.mock.lastCall?.[0].overrides).toEqual({});
    expect(screen.getByRole("button", { name: "Set own rules" })).toHaveFocus();
  });

  it("opens a channel that already has own rules instead of resetting them", async () => {
    const own = answering({ keywords: ["help"] });
    const { saved, user } = show({
      ...newConfig("discord", "Team", 1),
      overrides: { [ROOM]: own },
    });
    await user.click(details("Own rules for a channel"));
    await user.type(field("Channel ID"), `${ROOM}{Enter}`);
    expect(select("Rules for")).toHaveValue(ROOM);
    expect(details("Keywords")).toHaveAccessibleDescription("1");
    expect(saved).not.toHaveBeenCalled();
  });

  it("sets what else the bot reads, and says when none of it is kept", async () => {
    const { saved, user } = show(configOf());
    await user.click(details("Context"));
    await user.click(toggle("Read webhooks and alerts"));
    expect(screen.getByText(/Nothing from bots and webhooks/u)).toBeVisible();
    await pickOption(user, select("Keep other messages for"), "1 hour");
    expect(screen.queryByText(/Nothing from bots and webhooks/u)).toBeNull();
    await pickOption(user, select("Messages the bot reads first"), "Up to 30");
    await user.click(toggle("Read other bots"));
    await user.click(toggle("Follow edits"));
    await user.click(toggle("Keep up while answering"));
    expect(saved.mock.lastCall?.[0].rules).toEqual(
      answering({
        context: 30,
        retention: 3600,
        read_bots: true,
        read_webhooks: true,
        read_edits: true,
        live_updates: true,
      }),
    );
  });

  it("reads platform history only once turned on, apart from keeping up", async () => {
    const { saved, user } = show(configOf());
    await user.click(details("Context"));
    expect(toggle("Read platform history")).not.toBeChecked();
    expect(
      screen.getByText(/before it was connected.*sent to your AI provider/u),
    ).toBeVisible();
    await user.click(toggle("Read platform history"));
    expect(saved.mock.lastCall?.[0].rules).toEqual(
      answering({ platform_history: true }),
    );
    expect(details("Context")).toHaveAccessibleDescription(
      "Up to 10 messages, older on request",
    );

    expect(screen.queryByText(/Not for questions in a thread/u)).toBeNull();
    await pickOption(user, select("Where to answer"), "In the channel");
    expect(screen.getByText(/Not for questions in a thread/u)).toBeVisible();
    await pickOption(user, select("Messages the bot reads first"), "None");
    expect(
      screen.getByText("No effect while the bot reads no messages first."),
    ).toBeVisible();
  });

  it.each(["discord", "slack"] as const)(
    "lets a channel opt out of app tools on %s without changing other rules",
    async (provider) => {
      const base = answering({ app_tools: true });
      const own = answering({ app_tools: true });
      const config = configOf({
        provider,
        rules: base,
        overrides: {
          [ROOM]: own,
          [OTHER_ROOM]: answering({ app_tools: true }),
        },
      });
      const { saved, user } = show(config);

      await pickOption(user, select("Rules for"), `${ROOM} (own rules)`);
      expect(toggle("Use app tools")).toBeChecked();
      await user.click(toggle("Use app tools"));
      expect(saved.mock.lastCall?.[0]).toEqual({
        ...config,
        rules: base,
        overrides: {
          [ROOM]: { ...own, app_tools: false },
          [OTHER_ROOM]: answering({ app_tools: true }),
        },
      });
    },
  );

  it("keeps an app-tools opt-out and custom context values while editing context", async () => {
    const rules = answering({
      app_tools: false,
      context: 0,
      retention: 0,
      read_bots: false,
      read_webhooks: false,
    });
    const { saved, user } = show(configOf({ rules }));

    expect(toggle("Use app tools")).not.toBeChecked();
    await user.click(details("Context"));
    await user.click(toggle("Read platform history"));

    expect(saved.mock.lastCall?.[0].rules).toEqual({
      ...rules,
      platform_history: true,
    });
  });

  it("turns platform history on for one channel with its own rules alone", async () => {
    const config = configOf({ overrides: { [OTHER_ROOM]: answering() } });
    const { saved, user } = show(config);
    await pickOption(user, select("Rules for"), `${OTHER_ROOM} (own rules)`);
    await user.click(details("Context"));
    await user.click(toggle("Read platform history"));
    expect(saved.mock.lastCall?.[0]).toEqual({
      ...config,
      overrides: { [OTHER_ROOM]: answering({ platform_history: true }) },
    });
  });

  it("offers no platform history while the bot does not answer", async () => {
    const { user } = show(configOf({ rules: defaultRules() }));
    await user.click(details("Context"));
    expect(
      screen.queryByRole("switch", { name: "Read platform history" }),
    ).toBeNull();
  });

  it("says that a new Discord thread opens first and stays without an answer", async () => {
    const { user } = show(configOf());
    expect(screen.queryByText(/stays even if the answer fails/u)).toBeNull();
    await pickOption(user, select("Where to answer"), "In a thread");
    expect(screen.getByText(/stays even if the answer fails/u)).toBeVisible();
  });

  it("mentions rereading on Slack only while the bot reads messages first", async () => {
    const { user } = show(configOf({ provider: "slack" }));
    await user.click(details("Context"));
    expect(screen.getByText(/reread this conversation/u)).toBeVisible();
    await pickOption(user, select("Messages the bot reads first"), "None");
    expect(screen.queryByText(/reread this conversation/u)).toBeNull();
  });

  it("says what keeps an answer to another bot from happening", async () => {
    const { saved, user } = show(configOf());
    await user.click(details("Triggers"));
    await user.click(toggle("Mentions by other bots"));
    expect(saved.mock.lastCall?.[0].rules.answer_bots).toBe(true);
    expect(screen.getByText(/until other bots are read/u)).toBeVisible();
    await user.click(toggle("Mentions of the bot"));
    expect(screen.getByText("No effect while mentions are off.")).toBeVisible();
  });

  it.each(["discord", "slack"] as const)(
    "turns memory on %s back on for everyone it was for",
    async (provider) => {
      const config = configOf({
        provider,
        // An audience from before memory was turned off.
        rules: answering({ memory_scope: "all", memory_in_rooms: true }),
      });
      const { saved, user } = show(config);
      expect(details("Memory and profile")).toHaveAccessibleDescription("Off");
      await user.click(details("Memory and profile"));
      await user.click(toggle("Use the bot’s memory"));
      expect(saved.mock.lastCall?.[0]).toEqual({
        ...config,
        rules: { ...config.rules, memory: true },
      });
      expect(details("Memory and profile")).toHaveAccessibleDescription(
        "Memory, everyone",
      );
    },
  );

  it("turns memory back on for only the people chosen before", async () => {
    const rules = answering({ memory_scope: "selected", memory_users: [USER] });
    const { saved, user } = show(configOf({ rules }));
    await user.click(details("Memory and profile"));
    await user.click(toggle("Use the bot’s memory"));
    expect(saved.mock.lastCall?.[0].rules).toEqual({ ...rules, memory: true });
  });

  it.each([
    ["discord", 1],
    ["slack", 0],
  ] as const)(
    "tells on Discord alone that the bot takes notes: %s",
    async (provider, count) => {
      const { user } = show(configOf({ provider }));
      await user.click(details("Memory and profile"));
      expect(screen.queryAllByText(/takes notes from/u)).toHaveLength(count);
    },
  );

  it("asks before more people get memory, and takes channels back each time", async () => {
    const rules = answering({
      memory: true,
      memory_scope: "selected",
      memory_users: [USER],
      memory_in_rooms: true,
    });
    const { saved, user } = show(configOf({ rules }));
    await user.click(details("Memory and profile"));
    const audience = select("Use them in answers to");

    await pickOption(user, audience, "Everyone the bot answers");
    expect(saved).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(audience).toHaveValue("selected");
    expect(audience).toHaveFocus();

    await pickOption(user, audience, "Everyone the bot answers");
    await user.click(
      screen.getByRole("button", { name: "Share with everyone" }),
    );
    expect(saved.mock.lastCall?.[0].rules).toEqual({
      ...rules,
      memory_scope: "all",
      memory_in_rooms: false,
    });

    // Fewer people are not asked about.
    await pickOption(user, audience, "People I choose");
    expect(saved.mock.lastCall?.[0].rules).toMatchObject({
      memory_scope: "selected",
      memory_users: [USER],
    });
  });

  it("asks before memory reaches channels, and not to take it back", async () => {
    const rules = answering({ memory: true, memory_scope: "all" });
    const { saved, user } = show(configOf({ rules }));
    await user.click(details("Memory and profile"));
    await user.click(toggle("Also in channels"));
    expect(toggle("Also in channels")).not.toBeChecked();
    expect(saved).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Use in channels" }));
    expect(toggle("Also in channels")).toBeChecked();
    expect(toggle("Also in channels")).toHaveFocus();
    await user.click(toggle("Also in channels"));
    expect(saved.mock.lastCall?.[0].rules).toEqual(rules);
  });

  it("keeps an earlier audience until another is chosen, then names its people", async () => {
    const bot = "B0123456789";
    const member = "U0123456789";
    const config = configOf({
      provider: "slack",
      users: [member, bot],
      rules: answering({ memory: true }),
    });
    const { saved, user } = show(config);
    await user.click(details("Memory and profile"));
    const audience = select("Use them in answers to");
    expect(audience.textContent).toBe("Listed people");
    expect(
      screen.queryByRole("switch", { name: "Also in channels" }),
    ).toBeNull();

    await pickOption(user, audience, "People I choose");
    expect(saved).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Share with them" }));
    // The engine refuses bots here.
    expect(saved.mock.lastCall?.[0]).toEqual({
      ...config,
      rules: {
        ...config.rules,
        memory_scope: "selected",
        memory_users: [member],
        memory_in_rooms: false,
      },
    });

    await user.type(field("People who get them"), `${bot}{Enter}`);
    expect(screen.getByRole("alert")).toHaveTextContent("is a bot");
    expect(saved).toHaveBeenCalledTimes(1);
    await user.clear(field("People who get them"));
    await user.click(
      screen.getByRole("button", { name: `Remove member ${member}` }),
    );
    expect(saved.mock.lastCall?.[0].rules.memory_users).toEqual([]);
    expect(saved.mock.lastCall?.[0].users).toEqual([member, bot]);
    expect(screen.getByText(/No one yet, so nothing is used/u)).toBeVisible();
  });

  it("gives a channel with own rules its own choice of memory", async () => {
    const rules = answering({ memory: true, memory_scope: "all" });
    const config = configOf({ rules, overrides: { [OTHER_ROOM]: rules } });
    const { saved, user } = show(config);
    await pickOption(user, select("Rules for"), `${OTHER_ROOM} (own rules)`);
    await user.click(details("Memory and profile"));
    expect(screen.getByText("Off: nothing is used here.")).toBeVisible();
    await user.click(toggle("Use them in this channel"));
    await user.click(screen.getByRole("button", { name: "Use here" }));
    expect(saved.mock.lastCall?.[0]).toEqual({
      ...config,
      overrides: { [OTHER_ROOM]: { ...rules, memory_in_rooms: true } },
    });
  });

  it("says that an earlier audience of roles alone shares nothing", async () => {
    const { user } = show(
      configOf({
        users: [],
        roles: ["400000000000000001"],
        rules: answering({ memory: true }),
      }),
    );
    await user.click(details("Memory and profile"));
    expect(screen.getByText(/A role is not enough/u)).toBeVisible();
    expect(screen.getByText(/No one is listed by ID/u)).toBeVisible();
  });

  it("offers no memory or profile while the bot does not answer", () => {
    show(configOf({ rules: defaultRules() }));
    expect(
      screen.queryByRole("button", { name: "Memory and profile" }),
    ).toBeNull();
  });

  it("saves a status emoji by its name and wants each one different", async () => {
    const { saved, user } = show(configOf({ provider: "slack" }));
    await user.click(details("Reply details"));
    await user.type(field("Reaction while answering"), ":eyes:");
    await user.tab();
    expect(saved.mock.lastCall?.[0].rules.processing).toBe("eyes");
    await user.type(field("Reaction when answered"), "eyes{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("its own emoji");
    expect(saved).toHaveBeenCalledTimes(1);
  });

  it("keeps a time another client set as a choice", async () => {
    const rules = answering({ channel_follow: 5400 });
    const { user } = show(configOf({ rules }));
    await user.click(details("Follow-ups"));
    expect(select("Keep answering in the channel for").textContent).toBe(
      "90 minutes",
    );
  });

  it("says when nothing starts an answer", async () => {
    const { user } = show(configOf());
    await user.click(details("Triggers"));
    await user.click(toggle("Mentions of the bot"));
    expect(screen.getByText(/Nothing starts an answer yet/u)).toBeVisible();
  });

  it("tells when the thread rule leaves a trigger without effect", async () => {
    const rules = answering({ mention: false, replied: true });
    const { user } = show(configOf({ provider: "slack", rules }));
    expect(screen.getByText(/Nothing starts an answer yet/u)).toBeVisible();
    expect(
      screen.getByText(/Nothing counts there while mentions/u),
    ).toBeVisible();
    await user.click(details("Triggers"));
    expect(screen.getByText(/^No effect on Slack/u)).toBeVisible();
    await pickOption(
      user,
      select("In threads"),
      "Every message after any start",
    );
    expect(screen.queryByText(/Nothing starts an answer yet/u)).toBeNull();
    expect(screen.getByText("Slack has these only in threads.")).toBeVisible();
  });

  it("changes nothing while disabled", async () => {
    const { user } = show(configOf(), { disabled: true });
    await user.click(details("Keywords"));
    expect(toggle("Answer automatically")).toBeDisabled();
    expect(select("Preset")).toBeDisabled();
    expect(field("Add a keyword")).toBeDisabled();
  });

  it("renders nothing for a webhook", () => {
    show(configOf({ provider: "incoming" }));
    expect(
      screen.queryByRole("switch", { name: "Answer automatically" }),
    ).toBeNull();
    expect(screen.queryByRole("button", { name: "Try a message" })).toBeNull();
  });
});

describe("the message test", () => {
  const section = () =>
    within(screen.getByRole("group", { name: "Try a message" }));
  const check = () => section().getByRole("button", { name: "Check message" });

  it("asks about the described message and drops an outdated answer", async () => {
    const test = vi.fn<Test>((message) =>
      Promise.resolve({
        action: "respond",
        reason: "mention",
        thread: message.id,
      }),
    );
    const { user } = show(configOf(), { test });
    await user.click(details("Try a message"));
    await user.type(section().getByLabelText("Message"), "hello");
    await user.click(check());
    expect(test).toHaveBeenCalledWith(
      expect.objectContaining({
        room: ROOM,
        sender: USER,
        thread: null,
        text: "hello",
        dm: false,
        mentioned: true,
      }),
    );
    expect(
      await section().findByText(
        "The bot answers in a new thread. It mentions the bot.",
      ),
    ).toBeVisible();
    await user.click(
      section().getByRole("checkbox", { name: "In a new thread" }),
    );
    expect(section().queryByText(/^The bot answers/u)).toBeNull();
  });

  it("tries open and blocked places, people, and roles of an open connection", async () => {
    const test = vi.fn<Test>(() =>
      Promise.resolve({
        action: "ignore",
        reason: "unauthorized",
        thread: null,
      }),
    );
    const role = "400000000000000001";
    const { user } = show(
      {
        ...newConfig("discord", "Team", 1),
        // Kept, but not in use.
        rooms: [ROOM],
        users: ["300000000000000009"],
        blocked_rooms: [OTHER_ROOM],
        blocked_users: [USER],
        blocked_roles: [role],
      },
      { test },
    );
    await user.click(details("Try a message"));
    await user.click(check());
    const open = test.mock.lastCall?.[0];
    expect(open).toMatchObject({ dm: false, roles: [] });
    expect([ROOM, OTHER_ROOM]).not.toContain(open?.room);
    expect(open?.sender).not.toBe(USER);
    const places = await openOptions(user, section().getByLabelText("Sent in"));
    expect(places.map(({ textContent }) => textContent)).toEqual([
      "Any channel",
      `${OTHER_ROOM} (blocked)`,
      "Direct message",
    ]);
    await user.keyboard("{Escape}");

    await pickOption(
      user,
      section().getByLabelText("Sent in"),
      `${OTHER_ROOM} (blocked)`,
    );
    await pickOption(
      user,
      section().getByLabelText("Sent by"),
      `${USER} (blocked)`,
    );
    await pickOption(
      user,
      section().getByLabelText("Their role"),
      `${role} (blocked)`,
    );
    await user.click(check());
    expect(test).toHaveBeenLastCalledWith(
      expect.objectContaining({
        room: OTHER_ROOM,
        sender: USER,
        roles: [role],
      }),
    );
  });

  it("tries an edit by a webhook, but no webhook in a direct message", async () => {
    const test = vi.fn<Test>(() =>
      Promise.resolve({ action: "store", reason: "edited", thread: null }),
    );
    const { user } = show(newConfig("slack", "Team", 1), { test });
    await user.click(details("Try a message"));
    await pickOption(user, section().getByLabelText("Written by"), "A webhook");
    await user.click(section().getByRole("checkbox", { name: "Edited later" }));
    await user.click(check());
    expect(test).toHaveBeenLastCalledWith(
      expect.objectContaining({ bot: false, webhook: true, edited: true }),
    );
    expect(
      await section().findByText(/^No answer\. An edit only corrects/u),
    ).toBeVisible();
    await pickOption(
      user,
      section().getByLabelText("Sent in"),
      "Direct message",
    );
    await user.click(check());
    expect(test).toHaveBeenLastCalledWith(
      expect.objectContaining({ dm: true, webhook: false }),
    );
  });

  it("never shows an engine code it does not know", async () => {
    const test = vi.fn<Test>(() =>
      Promise.resolve({ action: "ignore", reason: "new_code", thread: null }),
    );
    const { user } = show(configOf(), { test });
    await user.click(details("Try a message"));
    await user.click(check());
    expect(await section().findByText("No answer.")).toBeVisible();
  });

  it("sends a direct message without a channel, thread, or role", async () => {
    const test = vi.fn<Test>(() =>
      Promise.resolve({
        action: "ignore",
        reason: "unauthorized",
        thread: null,
      }),
    );
    const { user } = show(configOf({ roles: ["400000000000000001"] }), {
      test,
    });
    await user.click(details("Try a message"));
    await pickOption(
      user,
      section().getByLabelText("Their role"),
      "400000000000000001",
    );
    await user.click(
      section().getByRole("checkbox", { name: "In a new thread" }),
    );
    await pickOption(
      user,
      section().getByLabelText("Sent in"),
      "Direct message",
    );
    await pickOption(
      user,
      section().getByLabelText("Sent by"),
      "Someone not listed",
    );
    await user.click(check());
    const sent = test.mock.lastCall?.[0];
    expect(sent).toMatchObject({ dm: true, thread: null, roles: [] });
    expect([ROOM, OTHER_ROOM]).not.toContain(sent?.room);
    expect(sent?.sender).not.toBe(USER);
    expect(
      await section().findByText(/^No answer\. .*not allowed/u),
    ).toBeVisible();
  });

  it("tells why the engine could not check it", async () => {
    const test = vi.fn<Test>(() =>
      Promise.reject(new RequestError(429, "limited")),
    );
    const { user } = show(configOf(), { test });
    await user.click(details("Try a message"));
    await user.click(check());
    expect(await section().findByRole("alert")).toHaveTextContent(
      "Too many requests",
    );
  });

  it("is off without a way to ask", async () => {
    const { user } = show(configOf());
    await user.click(details("Try a message"));
    expect(check()).toBeDisabled();
  });
});

describe("channel presets", () => {
  it("are each recognized as themselves", () => {
    for (const { id, rules } of PRESETS) {
      expect(presetOf(changed(answering(), rules, "discord"))).toBe(id);
    }
  });

  it("lose the options that the engine refuses together", () => {
    const rules = answering({ initiator_only: true, broadcast: true });
    expect(
      changed(rules, { threads: "all", reply: "channel" }, "slack"),
    ).toMatchObject({ initiator_only: false, broadcast: false });
  });

  it.each([
    ["(?=a)b", "lookahead"],
    ["(?<!a)b", "lookahead"],
    [String.raw`(a)\1`, "backreferences"],
    ["a|", "every message"],
    ["(a", "valid"],
  ])("refuse the expression %s", (pattern, reason) => {
    expect(
      keywordsProblem(answering({ keywords: [pattern], match_mode: "regex" })),
    ).toContain(reason);
  });

  it.each([String.raw`\(?=a`, "[(?=]a", "(?i)help", "(?P<word>help)"])(
    "leave the expression %s to the engine",
    (pattern) => {
      expect(
        keywordsProblem(
          answering({ keywords: [pattern], match_mode: "regex" }),
        ),
      ).toBeNull();
    },
  );

  it("measure keywords in bytes and compare them as they match", () => {
    expect(
      keywordsProblem(answering({ keywords: ["가".repeat(67)] })),
    ).toContain("bytes");
    const keywords = ["Help", "help"];
    expect(keywordsProblem(answering({ keywords }))).toContain("twice");
    expect(
      keywordsProblem(answering({ keywords, case_sensitive: true })),
    ).toBeNull();
  });

  it("read emoji as each platform writes them", () => {
    expect(emojiName(":thumbsup::skin-tone-2:", "slack")).toBe(
      "thumbsup::skin-tone-2",
    );
    expect(emojiProblem("thumbsup::skin-tone-2", "slack")).toBeNull();
    expect(emojiProblem("👀", "slack")).not.toBeNull();
    expect(emojiName("<a:party:123>", "discord")).toBe("party:123");
    expect(emojiProblem("party:123", "discord")).toBeNull();
    expect(emojiProblem("👀", "discord")).toBeNull();
    expect(emojiProblem("1️⃣", "discord")).toBeNull();
    expect(emojiProblem(":eyes:", "discord")).not.toBeNull();
    expect(emojiProblem("ok👀", "discord")).not.toBeNull();
  });

  it("name times in whole units", () => {
    expect([1, 90, 1800, 3600, 172_800].map(duration)).toEqual([
      "1 second",
      "90 seconds",
      "30 minutes",
      "1 hour",
      "2 days",
    ]);
  });
});
