import { ChevronRight, Plus } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import type { Bot, ChatEvent } from "../connection";
import { Pager } from "../profile/DocumentParts";
import { useRead } from "../profile/useProfileRead";
import { useSettingsSheet } from "../settings/detailRoute";
import { LoadingRows } from "../settings/LoadingRows";
import { Announcer } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import { parseRouteId } from "../shell/navigation";
import { listSkills, type Skill } from "./api";
import { SkillSwitch } from "./SkillControls";
import { failureText, SkillDetail } from "./SkillDetail";
import { SkillForm } from "./SkillForm";

/** The page's ID in Settings and the DOM ID its search result jumps to. */
export const SKILLS_ID = "skills";

const NEW = "new";
const PAGE = 50;
const NO_EVENTS: readonly ChatEvent[] = [];

/** Settings → Skills: those of every bot; the address names the one open. */
export function SkillsPage({
  engineKey,
  online,
  events = NO_EVENTS,
  bots,
  botId,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly events?: readonly ChatEvent[] | undefined;
  readonly bots: readonly Bot[];
  /** The bot the chat shows. */
  readonly botId: number | undefined;
}) {
  // A change of a shared skill names no bot.
  const revision = useMemo(
    () =>
      events.findLast(
        (event) => event.kind === "document_changed" && event.botId === 0n,
      )?.cursor,
    [events],
  );
  const [offset, setOffset] = useState(0);
  const load = useCallback(
    async () => ({ ...(await listSkills(engineKey, offset, PAGE)), offset }),
    [engineKey, offset],
  );
  const { data, failure, refresh, accept } = useRead(
    online ? load : null,
    revision,
  );
  // The last skill of the last page is gone.
  if (data?.items.length === 0 && offset > 0 && data.offset === offset) {
    setOffset(Math.max(0, offset - PAGE));
  }
  const { id: openId, show, close } = useSettingsSheet(SKILLS_ID);
  const [note, setNote] = useState<PlainKey | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  /** The button of what is open. */
  const returnFocus = useRef<HTMLElement>(null);
  const remember = (button: HTMLButtonElement | null) => {
    if (button !== null) returnFocus.current = button;
  };
  /** What had opened it is gone, so the page takes the focus. */
  const orphaned = useRef(false);
  useEffect(() => {
    if (openId !== null || !orphaned.current) return;
    orphaned.current = false;
    document
      .querySelector<HTMLElement>('[data-slot="settings-page-title"]')
      ?.focus({ preventScroll: true });
  }, [openId]);

  const open = (id: string) => {
    setNote(null);
    setProblem(null);
    show(id);
  };
  const leave = (next: PlainKey) => {
    setNote(next);
    orphaned.current = true;
    close();
    refresh();
  };
  const put = (skill: Skill) => {
    if (data !== undefined) {
      accept({
        ...data,
        items: data.items.map((item) => (item.id === skill.id ? skill : item)),
      });
    }
    refresh();
  };
  const add = (
    <Button
      ref={openId === NEW ? remember : undefined}
      size="sm"
      disabled={data === undefined || !online}
      onClick={() => {
        open(NEW);
      }}
    >
      <Plus aria-hidden="true" className="size-4" />
      {t("skills.new")}
    </Button>
  );
  const empty = data?.total === 0;
  const error = failureText(failure);
  const target = openId === null ? null : parseRouteId(openId);

  return (
    <SettingsPage
      title={t("settings.page.skills")}
      description={t("skills.page.description")}
      action={empty ? undefined : add}
    >
      <Announcer note={note === null ? null : t(note)} />
      <SettingsSection
        id={SKILLS_ID}
        busy={online && data === undefined && error === null}
        description={
          online ? undefined : <span role="status">{t("skills.offline")}</span>
        }
      >
        <Problem onRetry={refresh}>{online ? error : null}</Problem>
        <Problem>{problem === null ? null : t(problem)}</Problem>
        {data === undefined ? (
          online && error === null ? (
            <SettingsGroup>
              <LoadingRows>{t("skills.loading")}</LoadingRows>
            </SettingsGroup>
          ) : null
        ) : empty ? (
          <SettingsGroup>
            <div className="flex flex-col items-center gap-3 p-6 text-center">
              <p className="text-base font-medium">{t("skills.page.empty")}</p>
              <p className="text-sm text-muted-foreground">
                {t("skills.page.empty.hint")}
              </p>
              {add}
            </div>
          </SettingsGroup>
        ) : (
          <>
            <Pager
              offset={data.offset}
              count={data.items.length}
              total={data.total}
              size={PAGE}
              onOffset={setOffset}
            />
            <SettingsGroup>
              <ul>
                {data.items.map((skill) => (
                  <li key={skill.id} className="flex items-center gap-2 pr-3">
                    <Button
                      ref={String(skill.id) === openId ? remember : undefined}
                      variant="ghost"
                      aria-haspopup="dialog"
                      onClick={() => {
                        open(String(skill.id));
                      }}
                      className="
                        min-w-0 flex-1 justify-start gap-3 rounded-xl px-3 py-2
                        text-left font-normal whitespace-normal text-foreground
                      "
                    >
                      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                        <bdi className="text-base font-medium wrap-anywhere">
                          {skill.title}
                        </bdi>
                        <span
                          className="
                            line-clamp-2 text-sm wrap-anywhere
                            text-muted-foreground
                          "
                        >
                          {skill.summary}
                        </span>
                      </span>
                      <ChevronRight
                        aria-hidden="true"
                        className="size-4 shrink-0 text-muted-foreground"
                      />
                    </Button>
                    <SkillSwitch
                      engineKey={engineKey}
                      skill={skill}
                      label={t("skills.enable", { title: skill.title })}
                      disabled={!online}
                      onChanged={put}
                      onProblem={(next) => {
                        setProblem(next);
                        if (next !== null) refresh();
                      }}
                    />
                  </li>
                ))}
              </ul>
            </SettingsGroup>
          </>
        )}
      </SettingsSection>
      <DialogExit>
        {openId === NEW ? (
          <SkillForm
            key={NEW}
            engineKey={engineKey}
            online={online}
            skill={null}
            botId={null}
            returnFocus={returnFocus}
            onSaved={() => {
              setNote("skills.created");
              // The button of an empty page moves with its first skill.
              orphaned.current = empty;
              close();
              refresh();
            }}
            onStale={refresh}
            onClose={close}
          />
        ) : target === null ? null : (
          <SkillDetail
            key={target}
            engineKey={engineKey}
            online={online}
            id={target}
            bots={bots}
            botId={botId}
            revision={revision}
            returnFocus={returnFocus}
            onChanged={(skill) => {
              // One bot's own skills are in its profile.
              if (skill.shared) put(skill);
              else leave("skills.demoted");
            }}
            onDeleted={() => {
              leave("skills.deleted");
            }}
            onClose={close}
          />
        )}
      </DialogExit>
    </SettingsPage>
  );
}
