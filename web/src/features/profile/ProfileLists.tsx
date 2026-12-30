import { ChevronRight, FileClock, Plus, Puzzle } from "lucide-react";
import { useCallback, useRef, useState, type ReactNode } from "react";

import { t } from "../../i18n";
import { Badge, Button, DialogExit } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Problem } from "../settings/Problem";
import { SkillForm } from "../skills/SkillForm";
import {
  listActivity,
  listEntries,
  type Activity,
  type BrowseProps,
  type Entry,
  type Page,
} from "./api";
import { documentDate, Pager } from "./DocumentParts";
import { useProfileRead } from "./useProfileRead";

const PAGE = 20;

interface PageState<T> {
  readonly data: (Page<T> & { readonly offset: number }) | undefined;
  readonly error: string | null;
  readonly refresh: () => void;
  readonly setOffset: (offset: number) => void;
}

function usePage<T>(
  { engine, bot, profile }: BrowseProps,
  list: (
    key: string,
    botId: number,
    offset: number,
    limit: number,
  ) => Promise<Page<T>>,
) {
  const [offset, setOffset] = useState(0);
  const read = useCallback(
    async (key: string, id: number) => ({
      ...(await list(key, id, offset, PAGE)),
      offset,
    }),
    [list, offset],
  );
  const { data, error, refresh } = useProfileRead(
    engine.key,
    bot.id,
    read,
    profile,
  );
  return { data, error, refresh, setOffset };
}

function Rows<T>({
  page: { data, error, refresh, setOffset },
  empty,
  children,
}: {
  readonly page: PageState<T>;
  readonly empty: string;
  readonly children: (item: T) => ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2">
      <Problem onRetry={refresh}>{error}</Problem>
      {data === undefined ? (
        error === null && <p role="status">{t("common.loading")}</p>
      ) : (
        <>
          <Pager
            offset={data.offset}
            count={data.items.length}
            total={data.total}
            size={PAGE}
            onOffset={setOffset}
          />
          {data.total === 0 ? (
            <p className="py-4 text-sm text-muted-foreground">{empty}</p>
          ) : (
            <ul>{data.items.map(children)}</ul>
          )}
        </>
      )}
    </div>
  );
}

function listSkills(key: string, id: number, offset: number, limit: number) {
  return listEntries(key, id, "skills", "", offset, limit);
}

/** The first page supplies the skill count on About as well. */
export function useSkills(props: BrowseProps) {
  return usePage(props, listSkills);
}

export function Skills({
  browse,
  page,
}: {
  readonly browse: BrowseProps;
  readonly page: PageState<Entry>;
}) {
  const { engine, bot, onChanged, onOpen } = browse;
  const online = engine.status === "online";
  const add = useRef<HTMLButtonElement>(null);
  const [creating, setCreating] = useState(false);
  // An engine that knows no shared skills cannot make one here either.
  const known = page.data?.items.every(({ shared }) => shared !== undefined);
  return (
    <>
      {known === true && (
        <div className="flex flex-wrap items-center justify-end gap-2">
          {online ? null : (
            <p role="status" className="text-sm text-muted-foreground">
              {t("skills.offline")}
            </p>
          )}
          <Button
            ref={add}
            size="sm"
            disabled={!online}
            onClick={() => {
              setCreating(true);
            }}
          >
            <Plus aria-hidden="true" className="size-4" />
            {t("skills.new")}
          </Button>
        </div>
      )}
      <Rows<Entry> page={page} empty={t("skills.empty")}>
        {(entry) => (
          <li key={entry.id}>
            <Button
              variant="ghost"
              className="
                w-full justify-start gap-3 rounded-xl px-2 py-3 text-left
                whitespace-normal text-foreground
              "
              onClick={() => {
                onOpen(entry.id);
              }}
            >
              <Puzzle
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
              <span className="min-w-0 flex-1 wrap-anywhere">
                <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <bdi className="text-base">
                    <PlainText text={entry.title} />
                  </bdi>
                  {entry.shared === true && (
                    <Badge variant="outline">
                      {t(
                        entry.visibility === "selected"
                          ? "skills.selectedBots"
                          : "skills.allBots",
                      )}
                    </Badge>
                  )}
                </span>
                <span className="line-clamp-2 font-normal text-muted-foreground">
                  <PlainText text={entry.summary || entry.snippet} />
                </span>
                {entry.overridden === true && (
                  <span className="block font-normal text-warning">
                    {t("skills.overridden")}
                  </span>
                )}
              </span>
              <Badge variant={entry.enabled ? "success" : "secondary"}>
                {t(entry.enabled ? "skills.enabled" : "skills.disabled")}
              </Badge>
              <ChevronRight
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            </Button>
          </li>
        )}
      </Rows>
      <DialogExit>
        {creating ? (
          <SkillForm
            engineKey={engine.key}
            online={online}
            skill={null}
            botId={bot.id}
            bots={engine.bots}
            returnFocus={add}
            onSaved={() => {
              setCreating(false);
              onChanged();
            }}
            onStale={onChanged}
            onClose={() => {
              setCreating(false);
            }}
          />
        ) : null}
      </DialogExit>
    </>
  );
}

export function ActivityList(props: BrowseProps) {
  const page = usePage(props, listActivity);
  return (
    <Rows<Activity> page={page} empty={t("profile.activity.empty")}>
      {(item) => (
        <li key={`${String(item.id)}:${String(item.version)}`}>
          <Button
            variant="ghost"
            className="
              w-full justify-start gap-3 rounded-xl px-2 py-3 text-left
              whitespace-normal text-foreground
            "
            onClick={() => {
              props.onOpen(item.id);
            }}
          >
            <FileClock
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
            <span className="min-w-0 flex-1 wrap-anywhere">
              <bdi className="block text-base">
                <PlainText text={item.title} />
              </bdi>
              <span className="text-xs font-normal text-muted-foreground">
                {item.version === 1
                  ? t("profile.activity.created")
                  : t("profile.activity.updated", {
                      version: String(item.version),
                    })}
                {" · "}
                <time dateTime={item.updated_at}>
                  {documentDate(new Date(item.updated_at))}
                </time>
              </span>
            </span>
            <ChevronRight
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
          </Button>
        </li>
      )}
    </Rows>
  );
}
