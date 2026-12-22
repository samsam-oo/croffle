import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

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
  defaultRules,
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
    name: "Team",
    provider: "discord",
    owner: 1,
    enabled: true,
    rooms: [ROOM, OTHER_ROOM],
    users: [USER],
    roles: [],
    grants: [],
    rules: answering(),
    overrides: {},
    instructions: "",
    rate: 20,
    ...change,
  };
}

/** Holds the config as the page does, and tells every reported change. */
function show(
  initial: ChannelConfig,
  options: { readonly test?: Test; readonly disabled?: boolean } = {},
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
    await user.selectOptions(select("Preset"), "Keywords only");
    expect(screen.getByText(/Nothing starts an answer yet/u)).toBeVisible();
    await user.type(field("Add a keyword"), "help{Enter}");
    expect(screen.getByText("Answers 1 keyword.")).toBeVisible();
    expect(field("Add a keyword")).toHaveFocus();
  });

  it("applies a preset and keeps the keywords and reactions", async () => {
    const rules = answering({ keywords: ["help"], processing: "👀" });
    const { saved, user } = show(configOf({ rules }));
    await user.selectOptions(select("Preset"), "Mention, then a thread");
    expect(saved.mock.lastCall?.[0].rules).toMatchObject({
      reply: "thread",
      threads: "after_mention",
      keywords: ["help"],
      processing: "👀",
    });
    await user.click(details("Triggers"));
    await user.click(toggle("Every channel message"));
    expect(select("Preset")).toHaveDisplayValue("Custom");
  });

  it("gives one channel its own rules and takes them back", async () => {
    const config = configOf();
    const { saved, user } = show(config);
    await user.selectOptions(select("Rules for"), ROOM);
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
    await user.selectOptions(matching, "regex");
    expect(screen.getByRole("alert")).toHaveTextContent("Not changed.");
    expect(matching).toHaveValue("contains");
    expect(saved).not.toHaveBeenCalled();
  });

  it("offers each provider its own options and drops ones that clash", async () => {
    const rules = answering({ broadcast: true });
    const { saved, user } = show(configOf({ provider: "slack", rules }));
    await user.click(details("Reply details"));
    expect(toggle("Also show thread answers in the channel")).toBeChecked();
    await user.selectOptions(select("Where to answer"), "In the channel");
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
      await user.selectOptions(select("Preset"), "Every message");
      await user.selectOptions(select("Where to answer"), "In the channel");
      expect(last()?.rules).toMatchObject({
        all: true,
        reply: "channel",
        typing: false,
      });

      // A channel's own rules start from these; another's stay as they were.
      await user.selectOptions(select("Rules for"), ROOM);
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

  it.each(["discord", "slack"] as const)(
    "shares memory and profile on %s only where each is turned on",
    async (provider) => {
      const config = configOf({
        provider,
        overrides: { [OTHER_ROOM]: answering() },
      });
      const { saved, user } = show(config);
      const last = () => saved.mock.lastCall?.[0];
      expect(details("Memory and profile")).toHaveAccessibleDescription("Off");
      await user.click(details("Memory and profile"));
      expect(toggle("Use the bot’s memory")).not.toBeChecked();
      expect(toggle("Use your profile")).not.toBeChecked();
      expect(
        screen.getByText(/give this away to everyone in the conversation/u),
      ).toBeVisible();
      await user.click(toggle("Use the bot’s memory"));
      expect(last()).toEqual({
        ...config,
        rules: { ...config.rules, memory: true },
      });
      expect(details("Memory and profile")).toHaveAccessibleDescription(
        "Memory",
      );

      // A preset neither shares more nor takes it back.
      await user.selectOptions(select("Preset"), "Every message");
      expect(last()?.rules).toMatchObject({
        all: true,
        memory: true,
        user_profile: false,
      });

      // A channel with its own rules has its own choice.
      await user.selectOptions(select("Rules for"), OTHER_ROOM);
      expect(details("Memory and profile")).toHaveAccessibleDescription("Off");
      await user.click(details("Memory and profile"));
      await user.click(toggle("Use your profile"));
      expect(last()?.overrides).toEqual({
        [OTHER_ROOM]: answering({ user_profile: true }),
      });
      expect(last()?.rules).toMatchObject({
        memory: true,
        user_profile: false,
      });
    },
  );

  it("says that a role alone shares no memory or profile", async () => {
    const { user } = show(
      configOf({ users: [], roles: ["400000000000000001"] }),
    );
    await user.click(details("Memory and profile"));
    expect(screen.getByText(/A role is not enough/u)).toBeVisible();
    expect(screen.getByText(/No one is listed by user ID yet/u)).toBeVisible();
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
    expect(select("Keep answering in the channel for")).toHaveDisplayValue(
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
    await user.selectOptions(select("In threads"), "after_reply");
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
    await user.selectOptions(
      section().getByLabelText("Their role"),
      "400000000000000001",
    );
    await user.click(
      section().getByRole("checkbox", { name: "In a new thread" }),
    );
    await user.selectOptions(
      section().getByLabelText("Sent in"),
      "Direct message",
    );
    await user.selectOptions(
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
