import { ChevronRight, Search } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useT } from "../../i18n";
import {
  Button,
  Input,
  menuTrigger,
  SettingsGroup,
  SettingsJumpContext,
  SettingsPage,
  SettingsSection,
  type MenuEvent,
} from "../../ui";
import type { AiSettings } from "../ai/aiSettings";
import { PROVIDER_NAMES } from "../ai/names";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import type { ChannelStore } from "./channelStore";

function BotSearch({
  query,
  onQuery,
}: {
  readonly query: string;
  readonly onQuery: (query: string) => void;
}) {
  const t = useT();
  return (
    <div className="relative flex items-center">
      <Search
        aria-hidden="true"
        className="
          pointer-events-none absolute left-4 size-4 text-muted-foreground
        "
      />
      <Input
        type="search"
        aria-label={t("settings.bots.search")}
        placeholder={t("settings.bots.search")}
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(event) => {
          onQuery(event.target.value);
        }}
        className="rounded-full pl-10"
      />
    </div>
  );
}

/** The text of the page while it has no bots to list. */
function Empty({ children }: { readonly children: ReactNode }) {
  return (
    <p role="status" className="px-5 py-4 text-sm text-muted-foreground">
      {children}
    </p>
  );
}

/**
 * The first step of Bot settings: every bot, with the first model that
 * answers it and how many channels it answers on. That detail only helps to
 * tell the bots apart, so the list neither waits for it nor reports that it
 * could not be loaded; the bot's own page does.
 */
export function BotListPage({
  bots,
  loading,
  active,
  settings,
  revision,
  channelStore,
  channelsRevision,
  onMenu,
}: {
  readonly bots: readonly Bot[];
  /** More bots may still turn up. */
  readonly loading: boolean;
  /** Whether it is in use, not under a bot's page, which loads the same. */
  readonly active: boolean;
  readonly settings: AiSettings;
  /** Cursor of the newest AI setting change seen; a change reloads. */
  readonly revision: bigint;
  readonly channelStore: ChannelStore;
  /** Cursor of the newest channel change seen; a change reloads. */
  readonly channelsRevision: bigint;
  /** Opens the quick actions of a bot. */
  readonly onMenu: (event: MenuEvent, id: number) => void;
}) {
  const t = useT();
  const jumps = useContext(SettingsJumpContext);
  const { state } = useSyncExternalStore(
    settings.subscribe,
    settings.getSnapshot,
  );
  const { channels } = useSyncExternalStore(
    channelStore.subscribe,
    channelStore.getSnapshot,
  );
  useEffect(() => {
    if (active) void settings.load();
  }, [active, settings, revision, bots.length]);
  useEffect(() => {
    if (active) channelStore.load();
  }, [active, channelStore, channelsRevision]);
  const [query, setQuery] = useState("");
  const detailId = useId();

  const detailOf = (id: number) => {
    const parts: string[] = [];
    const step = state?.bots.find(({ botId }) => botId === id)?.steps[0];
    if (step?.provider === null) {
      parts.push(t("ai.auto"));
    } else if (step !== undefined) {
      parts.push(PROVIDER_NAMES[step.provider]);
      const account = state?.accounts.find(
        (entry) => entry.id === step.accountId,
      );
      if (account !== undefined) parts.push(account.label);
    }
    const count =
      channels?.connections.filter(({ config }) => config.owner === id)
        .length ?? 0;
    if (count > 0) parts.push(t("settings.bots.channels", { count }));
    return parts.join(" · ");
  };
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  const labels = botLabels(bots);
  const rows = bots
    .map(({ id, name }) => ({
      id,
      name,
      title: labels.get(id) ?? name,
      detail: detailOf(id),
    }))
    .filter(({ title, detail }) => {
      const text = `${title} ${detail}`.toLocaleLowerCase();
      return words.every((word) => text.includes(word));
    });

  return (
    <SettingsPage title={t("settings.page.botSettings")}>
      <SettingsSection>
        <BotSearch query={query} onQuery={setQuery} />
        <SettingsGroup>
          {rows.length > 0 ? (
            <ul aria-label={t("settings.group.bots")} className="flex flex-col">
              {rows.map(({ id, name, title, detail }) => (
                <li key={id}>
                  <Button
                    {...menuTrigger((event) => {
                      onMenu(event, id);
                    })}
                    variant="ghost"
                    data-settings-subpage={id}
                    aria-describedby={
                      detail === "" ? undefined : `${detailId}-${String(id)}`
                    }
                    onClick={() => {
                      jumps?.openPage(id);
                    }}
                    className="
                      w-full justify-start gap-4 rounded-2xl px-5 py-3 text-left
                      font-normal whitespace-normal
                      data-held:select-none
                    "
                  >
                    <BotAvatar name={name} botId={id} />
                    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                      <span
                        className="
                          text-sm font-medium wrap-break-word text-foreground
                        "
                      >
                        {title}
                      </span>
                      {detail === "" ? null : (
                        <span
                          id={`${detailId}-${String(id)}`}
                          aria-hidden="true"
                          className="
                            text-sm wrap-break-word text-muted-foreground
                          "
                        >
                          {detail}
                        </span>
                      )}
                    </span>
                    <ChevronRight
                      aria-hidden="true"
                      className="size-4 shrink-0"
                    />
                  </Button>
                </li>
              ))}
            </ul>
          ) : (
            <Empty>
              {bots.length > 0
                ? t("settings.bots.noMatch")
                : loading
                  ? t("common.loading")
                  : t("settings.noBots")}
            </Empty>
          )}
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
