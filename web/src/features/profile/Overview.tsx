import {
  CalendarClock,
  ChevronRight,
  MessageCirclePlus,
  Moon,
  UserRound,
} from "lucide-react";
import { useEffect, useState } from "react";

import { dateFormat, t } from "../../i18n";
import { Button, cn } from "../../ui";
import { loadIdeas } from "../ai/learningPolicy";
import { BotAvatar } from "../bots/BotAvatar";
import { PlainText } from "../chat/PlainText";
import {
  listEntries,
  type BrowseProps,
  type Entry,
  type Page,
  type Profile,
} from "./api";
import { Problem } from "../settings/Problem";
import { navigate } from "../shell/navigation";
import { useProfileRead, type ProfileRead } from "./useProfileRead";

const date = dateFormat({});

export function recentMemories(key: string, id: number) {
  return listEntries(key, id, "memories", "", 0, 3);
}

export function ProfileHero({
  profile,
  memories,
  skills,
  onNewChat,
  canStart,
}: {
  readonly profile: Profile;
  readonly memories: number | undefined;
  readonly skills: number | undefined;
  readonly onNewChat: () => void;
  readonly canStart: boolean;
}) {
  const [opened] = useState(Date.now);
  const since = new Date(profile.created_at);
  const days = Math.floor((opened - since.getTime()) / 86_400_000);
  return (
    <div
      className="
        flex flex-col items-center gap-1 px-5 pb-4 text-center wrap-anywhere
      "
    >
      <BotAvatar
        name={profile.name}
        size="xl"
        photo={profile.photo}
        look={profile.look}
        alive
      />
      <h3 className="mt-2 text-2xl font-semibold tracking-tight">
        <bdi>
          <PlainText text={profile.name} strict />
        </bdi>
      </h3>
      {profile.bio && (
        <p className="text-base">
          <bdi>
            <PlainText text={profile.bio} />
          </bdi>
        </p>
      )}
      <div
        className="
          mt-1 flex flex-wrap justify-center gap-x-2 gap-y-1 text-xs
          text-muted-foreground
        "
      >
        <time dateTime={profile.created_at} title={date(since)}>
          {days <= 0
            ? t("profile.days.first")
            : t("profile.days", { count: days })}
        </time>
        {memories !== undefined && (
          <span>· {t("profile.memoryCount", { count: memories })}</span>
        )}
        {skills !== undefined && (
          <span>· {t("profile.skillCount", { count: skills })}</span>
        )}
      </div>
      <Button
        className="mt-3 rounded-full px-6"
        onClick={onNewChat}
        disabled={!canStart}
      >
        <MessageCirclePlus aria-hidden="true" className="size-4" />
        {t("profile.newChat")}
      </Button>
    </div>
  );
}

function Personality({ content }: { readonly content: string }) {
  const [expanded, setExpanded] = useState(false);
  const long = content.length > 280 || content.split("\n", 5).length === 5;
  return (
    <section className="flex flex-col items-start gap-2">
      <h3 className="text-base font-semibold">{t("profile.soul")}</h3>
      <p
        className={cn(
          "w-full text-base leading-normal wrap-anywhere whitespace-pre-wrap",
          !expanded && long && "line-clamp-4",
          !content.trim() && "text-muted-foreground",
        )}
      >
        {content.trim() ? (
          <PlainText text={content} />
        ) : (
          t("profile.soul.empty")
        )}
      </p>
      {long && (
        <Button
          variant="ghost"
          size="sm"
          className="-ml-3"
          aria-expanded={expanded}
          onClick={() => {
            setExpanded(!expanded);
          }}
        >
          {t(expanded ? "profile.showLess" : "profile.showMore")}
        </Button>
      )}
    </section>
  );
}

function DreamIdeas({ engine, bot, profile }: BrowseProps) {
  const { data, error, refresh } = useProfileRead(
    engine.key,
    bot.id,
    loadIdeas,
    profile,
  );
  const [expired, setExpired] = useState<number>();
  const expires = data?.expires;
  useEffect(() => {
    if (expires === undefined) return;
    const timer = window.setTimeout(
      () => {
        setExpired(expires);
      },
      Math.max(0, expires - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [expires]);
  return (
    <section className="flex flex-col gap-2 rounded-xl bg-surface p-4 text-sm">
      <h3 className="flex items-center gap-2 text-base font-semibold">
        <Moon aria-hidden="true" className="size-4" /> {t("profile.ideas")}
      </h3>
      {error !== null ? (
        <Problem onRetry={refresh}>{error}</Problem>
      ) : data === undefined ? (
        <p role="status">{t("profile.ideas.loading")}</p>
      ) : data === null || expired === expires ? (
        <p className="text-muted-foreground">{t("profile.ideas.empty")}</p>
      ) : (
        <ul className="flex flex-col gap-2 wrap-anywhere">
          {data.ideas.map((idea) => (
            <li key={idea}>
              <PlainText text={idea} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

export function Overview({
  browse,
  recent,
}: {
  readonly browse: BrowseProps;
  readonly recent: ProfileRead<Page<Entry>>;
}) {
  const { bot, profile, onOpen } = browse;
  return (
    <div className="flex flex-col gap-5">
      <Personality content={profile.soul.content} />
      <Button
        variant="ghost"
        className="
          w-full justify-start gap-3 rounded-xl bg-surface px-4 py-3 text-left
          whitespace-normal text-foreground
        "
        onClick={() => {
          onOpen(profile.user.id);
        }}
      >
        <UserRound
          aria-hidden="true"
          className="size-5 shrink-0 text-muted-foreground"
        />
        <span className="min-w-0 flex-1 text-base font-semibold">
          {t("profile.aboutYou")}
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Button>
      <Button
        variant="ghost"
        className="
          -mt-3 w-full justify-start gap-3 rounded-xl bg-surface px-4 py-3
          text-left whitespace-normal text-foreground
        "
        onClick={() => {
          // In place of the profile, so Back leads to where that was opened.
          navigate("settings", `schedules/bots/${String(bot.id)}`, "replace");
        }}
      >
        <CalendarClock
          aria-hidden="true"
          className="size-5 shrink-0 text-muted-foreground"
        />
        <span className="min-w-0 flex-1 text-base font-semibold">
          {t("profile.schedules")}
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Button>
      <section>
        <h3 className="mb-2 text-base font-semibold">{t("profile.recent")}</h3>
        <Problem onRetry={recent.refresh}>{recent.error}</Problem>
        {recent.data === undefined ? (
          recent.error === null && (
            <p role="status">{t("profile.memories.loading")}</p>
          )
        ) : recent.data.total === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t("profile.memories.empty")}
          </p>
        ) : (
          <ul>
            {recent.data.items.map((item) => (
              <li key={item.id}>
                <Button
                  variant="ghost"
                  className="
                    w-full justify-start gap-3 rounded-xl px-2 py-2 text-left
                    whitespace-normal text-foreground
                  "
                  onClick={() => {
                    onOpen(item.id);
                  }}
                >
                  <span
                    className="
                      h-2 w-2 shrink-0 rounded-full bg-muted-foreground
                    "
                  />
                  <span className="min-w-0 flex-1 wrap-anywhere">
                    <bdi className="block text-base">
                      {item.role === "memory" ? (
                        t("profile.coreMemory")
                      ) : (
                        <PlainText text={item.title} />
                      )}
                    </bdi>
                    <span
                      className="
                        line-clamp-1 text-xs font-normal text-muted-foreground
                      "
                    >
                      {item.tags.length > 0 ? (
                        item.tags.slice(0, 3).map((tag) => (
                          <bdi key={tag} className="mr-2">
                            #<PlainText text={tag} />
                          </bdi>
                        ))
                      ) : (
                        <PlainText text={item.summary || item.snippet} />
                      )}
                    </span>
                  </span>
                  <ChevronRight
                    aria-hidden="true"
                    className="size-4 shrink-0 text-muted-foreground"
                  />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>
      <DreamIdeas {...browse} />
    </div>
  );
}
