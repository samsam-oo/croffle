import { CircleQuestionMark } from "lucide-react";
import { useRef, useState, type KeyboardEvent } from "react";

import { t, type PlainKey } from "../../i18n";
import { SettingsGroup, SettingsRow, SettingsSection, Switch } from "../../ui";
import { Disclosure } from "../chat/Disclosure";
import { idTexts, IdList, type IdText } from "./ChannelIds";
import { RateRow, SwitchRow } from "./ChannelRows";
import * as api from "./channels";
import { Expander } from "./Expander";
import { Confirm } from "./McpPage";

const ID_HELP: Readonly<Record<"discord" | "slack", PlainKey>> = {
  discord: "channelRules.access.ids.discord",
  slack: "channelRules.access.ids.slack",
};

/** The titles for the exceptions of a connection open to all. */
const BLOCKED_TITLES: Readonly<
  Record<"discord" | "slack", Readonly<Record<api.IdKind, PlainKey>>>
> = {
  discord: {
    rooms: "channelRules.access.blockedChannelIds",
    users: "channelRules.access.blockedUserIds",
    roles: "channelRules.access.blockedRoleIds",
  },
  slack: {
    rooms: "channelRules.access.blockedChannelIds",
    users: "channelRules.access.blockedMemberIds",
    // Slack has none; its list is never shown.
    roles: "channelRules.access.blockedRoleIds",
  },
};

/** The words for one list: of those let in, or of the `blocked` ones. */
function listText(
  provider: "discord" | "slack",
  kind: api.IdKind,
  blocked: boolean,
): IdText {
  const text = idTexts(provider)[kind];
  return blocked
    ? { ...text, title: t(BLOCKED_TITLES[provider][kind]), blocks: true }
    : text;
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
        label={t("channelRules.allChannels")}
        control={
          <span
            ref={control}
            data-settings-escape={escape}
            onKeyDown={onKeyDown}
            className="flex"
          >
            <Switch
              label={t("channelRules.allChannels")}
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
            question={t("channelRules.access.onlyListed", { count: lost })}
            confirm={t("channelRules.access.onlyListed.confirm")}
            keep={t("channelRules.access.onlyListed.keep")}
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
          label={t("channelRules.access.blockedChannels")}
          value={blockedValue(config.blocked_rooms.length)}
        >
          <IdList
            provider={provider}
            kind="rooms"
            text={listText(provider, "rooms", true)}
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
          text={listText(provider, "rooms", false)}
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
  return count === 0 ? t("channelRules.none") : String(count);
}

/** Everyone but the blocked people and roles, or only the listed ones. */
function PeopleGroup({ provider, config, onEdit }: AccessProps) {
  const { all_users: everyone, rules } = config;
  const discord = provider === "discord";
  const users = everyone ? config.blocked_users : config.users;
  const roles = everyone ? config.blocked_roles : config.roles;
  const lists = (
    <>
      <IdList
        provider={provider}
        kind="users"
        text={listText(provider, "users", everyone)}
        ids={users}
        onChange={(ids) => {
          onEdit(everyone ? { blocked_users: ids } : { users: ids });
        }}
      />
      {discord ? (
        <IdList
          provider={provider}
          kind="roles"
          text={listText(provider, "roles", everyone)}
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
    direct = t(
      discord
        ? "channelRules.direct.needsUsers"
        : "channelRules.access.needsPeople",
    );
  } else if (rules.dm && everyone && roles.length > 0) {
    direct = t("channelRules.access.rolesNoEffect");
  }
  return (
    <SettingsGroup>
      <SwitchRow
        label={t("channelRules.access.everyone")}
        checked={everyone}
        disabled={false}
        onChange={(checked) => {
          onEdit({ all_users: checked });
        }}
      />
      {everyone ? (
        <Expander
          key="blocked"
          label={t("channelRules.access.blockedPeople")}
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
        label={t("channelRules.direct")}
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
export function AccessSections(access: AccessProps) {
  const { provider, config, onEdit } = access;
  return (
    <>
      <SettingsSection title={t("channelRules.access.channels")}>
        <RoomsGroup {...access} />
      </SettingsSection>
      <SettingsSection title={t("channelRules.access.people")}>
        <PeopleGroup {...access} />
      </SettingsSection>
      <SettingsSection title={t("channelRules.access.limits")}>
        <SettingsGroup>
          <RateRow
            label={t("channelRules.access.limits.person")}
            rate={config.user_rate}
            minutes={config.user_rate_minutes}
            start={5}
            onChange={(rate, minutes) => {
              onEdit({ user_rate: rate, user_rate_minutes: minutes });
            }}
          />
          <RateRow
            label={t("channelRules.access.limits.total")}
            rate={config.rate}
            minutes={config.rate_minutes}
            start={20}
            onChange={(rate, minutes) => {
              onEdit({ rate, rate_minutes: minutes });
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
          summary={t("channelRules.access.ids")}
          title={t("channelRules.access.ids")}
        >
          <p>{t(ID_HELP[provider])}</p>
        </Disclosure>
      </SettingsSection>
    </>
  );
}
