import { CircleQuestionMark } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";

import { SettingsGroup, SettingsRow, SettingsSection, Switch } from "../../ui";
import { Disclosure } from "../chat/Disclosure";
import { ID_TEXTS, IdList, type IdText } from "./ChannelIds";
import { ChoiceRow, numberChoices, SwitchRow } from "./ChannelRows";
import * as api from "./channels";
import { Expander } from "./Expander";
import { Confirm } from "./McpPage";

const RATES: readonly number[] = [5, 10, 20, 40, 60, api.MAX_RATE];
/** For one person; 0 is no limit of their own. */
const USER_RATES: readonly number[] = [0, 2, 5, 10, 20];

const ID_HELP: Readonly<Record<"discord" | "slack", string>> = {
  discord:
    "Turn on Developer Mode in Discord's advanced settings, then right-click a channel, user, or role to copy its ID.",
  slack:
    "A channel's ID is at the bottom of its details, a member's in the ⋮ menu of their profile.",
};

/** The words for the exceptions of a connection open to all. */
function blockedText(text: IdText, title: string): IdText {
  return { ...text, title, empty: "No one is blocked yet.", blocks: true };
}

const BLOCKED_TEXTS: typeof ID_TEXTS = {
  discord: {
    rooms: {
      ...blockedText(ID_TEXTS.discord.rooms, "Blocked channel IDs"),
      empty: "The bot does not read or write there.",
    },
    users: blockedText(ID_TEXTS.discord.users, "Blocked user IDs"),
    roles: {
      ...blockedText(ID_TEXTS.discord.roles, "Blocked role IDs"),
      empty: "Blocks their members, but not in direct messages.",
    },
  },
  slack: {
    rooms: {
      ...blockedText(ID_TEXTS.slack.rooms, "Blocked channel IDs"),
      empty: "The bot does not read or write there.",
    },
    users: blockedText(ID_TEXTS.slack.users, "Blocked member IDs"),
    roles: ID_TEXTS.slack.roles,
  },
};

/**
 * Who, beyond the people the user knows, can spend the bot's AI account; null
 * while only listed people can.
 */
export function audienceText(
  provider: "discord" | "slack",
  access: {
    readonly all_rooms: boolean;
    readonly all_users: boolean;
    readonly dm: boolean;
  },
  owner: string,
): string | null {
  if (!access.all_users) return null;
  const uses = `can use ${owner}’s AI account`;
  if (provider === "slack") {
    return `Anyone who can reach this bot ${uses}, also people from other companies through Slack Connect.`;
  }
  return access.all_rooms || access.dm
    ? `Anyone in any server with this bot ${uses}. To keep others from adding it to theirs, turn off Public Bot in the Discord Developer Portal.`
    : `Anyone in the channels you add ${uses}.`;
}

/** How many messages a minute are handled, in all or of one person. */
export function RateRow({
  label,
  description,
  value,
  person = false,
  onChange,
}: {
  readonly label: string;
  readonly description?: string;
  readonly value: number;
  readonly person?: boolean;
  readonly onChange: (rate: number) => void;
}) {
  return (
    <ChoiceRow
      label={label}
      description={description}
      value={value}
      choices={numberChoices(person ? USER_RATES : RATES, value, (rate) =>
        rate === 0 ? "No limit" : `${String(rate)} a minute`,
      )}
      disabled={false}
      onChange={onChange}
    />
  );
}

interface AccessProps {
  readonly provider: "discord" | "slack";
  readonly config: api.ChannelConfig;
  readonly onEdit: (change: Partial<api.ChannelConfig>) => void;
}

/**
 * Every channel but the blocked ones, or only the listed ones. Each list is
 * kept while the other one counts. Going back to the listed ones asks first
 * when that removes the rules other channels have of their own.
 */
function RoomsGroup({ provider, config, onEdit }: AccessProps) {
  const control = useRef<HTMLSpanElement>(null);
  const [asking, setAsking] = useState(false);
  const listed = api.withRooms(config, { all_rooms: false });
  const lost =
    Object.keys(config.overrides).length - Object.keys(listed.overrides).length;
  // The rules may be gone, or the choice made, on another device.
  const asked = asking && config.all_rooms && lost > 0;
  const close = () => {
    setAsking(false);
    control.current?.querySelector<HTMLElement>("[role=switch]")?.focus();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && asked) {
      event.preventDefault();
      close();
    }
  };
  // Escape answers "Keep" from the switch and from the question alike.
  const escape = asked ? "" : undefined;
  return (
    <SettingsGroup>
      <SettingsRow
        label="All channels"
        description={
          !config.all_rooms
            ? "Only the channels below."
            : provider === "slack"
              ? "Every channel the bot is invited to, also later."
              : "Every channel the bot can see, also new ones."
        }
        control={
          <span
            ref={control}
            data-settings-escape={escape}
            onKeyDown={onKeyDown}
            className="flex"
          >
            <Switch
              label="All channels"
              checked={config.all_rooms}
              onCheckedChange={(checked) => {
                if (!checked && lost > 0) setAsking(!asked);
                else onEdit(api.withRooms(config, { all_rooms: checked }));
              }}
            />
          </span>
        }
      />
      {asked ? (
        <div
          data-settings-escape={escape}
          onKeyDown={onKeyDown}
          className="px-3 py-2"
        >
          <Confirm
            question={`Use only listed channels? This removes the own rules of ${lost === 1 ? "1 channel" : `${String(lost)} channels`} not in the list.`}
            confirm="Use the list"
            keep="Keep all"
            destructive
            busy={false}
            onConfirm={() => {
              onEdit(listed);
              close();
            }}
            onKeep={close}
          />
        </div>
      ) : null}
      {config.all_rooms ? (
        <Expander
          key="blocked"
          label="Blocked channels"
          value={blockedValue(config.blocked_rooms.length)}
        >
          <IdList
            provider={provider}
            kind="rooms"
            text={BLOCKED_TEXTS[provider].rooms}
            ids={config.blocked_rooms}
            onChange={(ids) => {
              onEdit(api.withRooms(config, { blocked_rooms: ids }));
            }}
          />
        </Expander>
      ) : (
        <IdList
          key="listed"
          provider={provider}
          kind="rooms"
          text={ID_TEXTS[provider].rooms}
          ids={config.rooms}
          onChange={(rooms) => {
            onEdit(api.withRooms(config, { rooms }));
          }}
        />
      )}
    </SettingsGroup>
  );
}

function blockedValue(count: number): string {
  return count === 0 ? "None" : String(count);
}

/** Everyone but the blocked people and roles, or only the listed ones. */
function PeopleGroup({ provider, config, onEdit }: AccessProps) {
  const { all_users: everyone, rules } = config;
  const discord = provider === "discord";
  const texts = everyone ? BLOCKED_TEXTS[provider] : ID_TEXTS[provider];
  const users = everyone ? config.blocked_users : config.users;
  const roles = everyone ? config.blocked_roles : config.roles;
  const lists = (
    <>
      <IdList
        provider={provider}
        kind="users"
        text={texts.users}
        ids={users}
        onChange={(ids) => {
          onEdit(everyone ? { blocked_users: ids } : { users: ids });
        }}
      />
      {discord ? (
        <IdList
          provider={provider}
          kind="roles"
          text={texts.roles}
          ids={roles}
          onChange={(ids) => {
            onEdit(everyone ? { blocked_roles: ids } : { roles: ids });
          }}
        />
      ) : null}
    </>
  );
  let direct: string | undefined;
  if (rules.dm && !everyone && users.length === 0) {
    direct = discord
      ? "Add people by their user ID first. Roles do not count here."
      : "Add people first.";
  } else if (rules.dm && everyone && roles.length > 0) {
    direct = "Blocked roles do not count here. Block people by their user ID.";
  }
  return (
    <SettingsGroup>
      <SwitchRow
        label="Everyone"
        description={
          everyone
            ? "Anyone who can write to the bot."
            : discord
              ? "Only the people and roles below."
              : "Only the people below."
        }
        checked={everyone}
        disabled={false}
        onChange={(checked) => {
          onEdit({ all_users: checked });
        }}
      />
      {everyone ? (
        <Expander
          key="blocked"
          label="Blocked people"
          value={blockedValue(users.length + roles.length)}
        >
          {lists}
        </Expander>
      ) : (
        <div key="listed" className="flex flex-col">
          {lists}
        </div>
      )}
      <SwitchRow
        label="Direct messages"
        description={direct}
        checked={rules.dm}
        disabled={false}
        onChange={(dm) => {
          onEdit({ rules: { ...rules, dm } });
        }}
      />
    </SettingsGroup>
  );
}

/** Where a platform bot is used, by whom, and how much. */
export function AccessSections({
  owner,
  ...access
}: AccessProps & {
  /** The answering bot in words. */
  readonly owner: string;
}) {
  const { provider, config, onEdit } = access;
  return (
    <>
      <SettingsSection
        title="Channels"
        description={
          config.all_rooms
            ? "Bots allowed to send on the Bots tab can post in all of them, too."
            : undefined
        }
      >
        <RoomsGroup {...access} />
      </SettingsSection>
      <SettingsSection
        title="People"
        description={
          audienceText(provider, { ...config, dm: config.rules.dm }, owner) ??
          undefined
        }
      >
        <PeopleGroup {...access} />
      </SettingsSection>
      <SettingsSection
        title="Limits"
        description="Messages over a limit get no answer."
      >
        <SettingsGroup>
          <RateRow
            label="Per person"
            value={config.user_rate}
            person
            onChange={(rate) => {
              onEdit({ user_rate: rate });
            }}
          />
          <RateRow
            label="In total"
            value={config.rate}
            onChange={(rate) => {
              onEdit({ rate });
            }}
          />
        </SettingsGroup>
        <Disclosure
          icon={
            <CircleQuestionMark
              aria-hidden="true"
              className="size-4 shrink-0"
            />
          }
          summary="Where to find IDs"
          title="Where to find IDs"
        >
          <p>{ID_HELP[provider]}</p>
        </Disclosure>
      </SettingsSection>
    </>
  );
}
