import { CircleDashed, Users, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  CheckboxRow,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { OpenRow } from "../settings/OpenRow";
import { Problem } from "../settings/Problem";
import {
  conflictOf,
  isConflict,
  shareSkill,
  skillProblem,
  unfit,
  type Audience,
  type SkillText,
} from "./api";
import { SkillLimit } from "./SkillControls";
import { UsedBy } from "./SkillTable";

const OWNER: Audience = { visibility: "owner" };
const ALL: Audience = { visibility: "all" };

const chosenIn = (audience: Audience | null): readonly number[] =>
  audience?.visibility === "selected" ? audience.bot_ids : [];

function isSame(a: Audience | null, b: Audience | null): boolean {
  const ids = chosenIn(b);
  return (
    a?.visibility === b?.visibility &&
    chosenIn(a).length === ids.length &&
    chosenIn(a).every((id) => ids.includes(id))
  );
}

/** What `picked` makes of `from`, as the button that does it says. */
function actionLabel(picked: Audience | null, from: Audience | null): string {
  switch (picked?.visibility) {
    case "all":
      return t("skills.share.all");
    case "selected":
      return t("skills.share.bots", { count: picked.bot_ids.length });
    case "owner":
      return t(
        from?.visibility === "owner" ? "skills.share" : "skills.share.stop",
      );
    case undefined:
      return t("skills.share");
  }
}

/** As wide as the picture of a bot with its room, so that the names line up. */
function RowIcon({ icon: Icon }: { readonly icon: LucideIcon }) {
  return (
    <span className="flex h-8 w-8 shrink-0 items-center justify-center">
      <Icon aria-hidden="true" className="size-5 text-muted-foreground" />
    </span>
  );
}

/** Why it was not done, and whether the same can never work. */
interface Refusal {
  readonly problem: PlainKey;
  readonly stale: boolean;
}

/** Chooses which bots use one skill or several; only its button changes that. */
export function ShareDialog({
  trigger,
  title,
  description,
  note,
  bots,
  owner,
  from,
  limited = false,
  disabled,
  onOpen,
  onApply,
}: {
  readonly trigger: ReactNode;
  readonly title: string;
  readonly description: string;
  readonly note?: ReactNode;
  readonly bots: readonly Bot[];
  /** Null once it is deleted, or `each` for several skills with their own. */
  readonly owner: number | "each" | null;
  /** Who uses it now; null where that differs. */
  readonly from: Audience | null;
  /** No bot can be added. */
  readonly limited?: boolean;
  readonly disabled: boolean;
  readonly onOpen?: () => void;
  readonly onApply: (audience: Audience) => Promise<Refusal | null>;
}) {
  const [open, setOpen] = useState(false);
  /** Undefined until something is chosen, and null for a choice of nothing. */
  const [chosen, setChosen] = useState<Audience | null>();
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const picked = chosen === undefined ? from : chosen;
  const names = botLabels(bots);
  const all = picked?.visibility === "all";
  const ids = chosenIn(picked);
  const choose = (next: Audience | null) => {
    setChosen(next);
    setRefusal((before) => (before?.stale === true ? before : null));
  };
  /** With nobody else, only the original bot is left, if there is one. */
  const chooseBots = (next: readonly number[]) => {
    choose(
      next.length > 0
        ? { visibility: "selected", bot_ids: next }
        : typeof owner === "number"
          ? OWNER
          : null,
    );
  };
  const mayAdd = (id: number) =>
    !limited || from?.visibility === "all" || chosenIn(from).includes(id);
  const apply = () => {
    if (picked === null || busy) return;
    setBusy(true);
    setRefusal(null);
    void onApply(picked)
      .then((refused) => {
        if (refused === null) setOpen(false);
        else setRefusal(refused);
      })
      .finally(() => {
        setBusy(false);
      });
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) return;
        onOpen?.();
        setChosen(undefined);
        setRefusal(null);
      }}
    >
      <DialogTrigger asChild>{trigger}</DialogTrigger>
      <DialogContent
        aria-busy={busy}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>
            {description}{" "}
            <span className="block">{t("skills.share.links")}</span>
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          {note}
          <div className="flex min-w-0 flex-col gap-1">
            {owner === "each" ? (
              <CheckboxRow
                className="min-h-12"
                media={<RowIcon icon={CircleDashed} />}
                label={t("skills.share.ownerOnly")}
                detail={t("skills.share.ownerOnly.hint")}
                checked={picked?.visibility === "owner"}
                disabled={busy}
                onCheckedChange={(checked) => {
                  choose(checked ? OWNER : null);
                }}
              />
            ) : null}
            <CheckboxRow
              className="min-h-12"
              media={<RowIcon icon={Users} />}
              label={t("skills.allBots")}
              detail={t("skills.usedBy.all")}
              checked={all}
              disabled={busy || (limited && from?.visibility !== "all")}
              onCheckedChange={(checked) => {
                if (checked) choose(ALL);
                else chooseBots([]);
              }}
            />
            {[...bots]
              .sort((a, b) => Number(b.id === owner) - Number(a.id === owner))
              .map(({ id, name }) => (
                <CheckboxRow
                  key={id}
                  className="min-h-12"
                  media={
                    <span
                      className="
                        flex h-8 w-8 shrink-0 items-center justify-center
                      "
                    >
                      <BotAvatar name={name} botId={id} size="sm" />
                    </span>
                  }
                  label={names.get(id) ?? name}
                  detail={id === owner ? t("skills.share.maker") : undefined}
                  checked={all || id === owner || ids.includes(id)}
                  disabled={busy || all || id === owner || !mayAdd(id)}
                  onCheckedChange={(checked) => {
                    chooseBots(
                      checked ? [...ids, id] : ids.filter((one) => one !== id),
                    );
                  }}
                />
              ))}
          </div>
          <Problem>{refusal === null ? null : t(refusal.problem)}</Problem>
        </DialogBody>
        <DialogFooter>
          <DialogCancel disabled={busy} />
          <Button
            disabled={
              disabled ||
              picked === null ||
              refusal?.stale === true ||
              isSame(picked, from)
            }
            aria-busy={busy}
            onClick={apply}
          >
            {actionLabel(picked, from)}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The bots that use a skill, a row that opens the choice of them. */
export function SkillShare({
  engineKey,
  skill,
  bots,
  disabled,
  onChanged,
  onStale,
}: {
  readonly engineKey: string;
  readonly skill: SkillText;
  readonly bots: readonly Bot[];
  readonly disabled: boolean;
  readonly onChanged: (skill: SkillText) => void;
  readonly onStale: () => void;
}) {
  /** As it was shown when the choice came up. */
  const [asked, setAsked] = useState(skill);
  const from: Audience =
    asked.visibility === "selected"
      ? {
          visibility: "selected",
          bot_ids: (asked.bot_ids ?? []).filter((id) => id !== asked.bot_id),
        }
      : asked.visibility === "all"
        ? ALL
        : OWNER;
  const apply = async (audience: Audience): Promise<Refusal | null> => {
    try {
      const next = await shareSkill(engineKey, asked, audience);
      onChanged({ ...next, content: asked.content });
      return null;
    } catch (error) {
      if (!isConflict(error))
        return { problem: skillProblem(error), stale: false };
      const { taken } = await conflictOf(engineKey, asked);
      if (!taken) onStale();
      return {
        problem: !taken
          ? "skills.problem.changed"
          : audience.visibility === "owner"
            ? "skills.problem.botName"
            : "skills.problem.name",
        stale: !taken,
      };
    }
  };
  return (
    <ShareDialog
      trigger={
        <OpenRow
          label={t("skills.column.bots")}
          description={t(
            skill.visibility === "all"
              ? "skills.usedBy.all"
              : skill.visibility === "selected"
                ? "skills.usedBy.selected"
                : "skills.usedBy.one",
          )}
          value={
            <UsedBy
              skill={skill}
              bots={bots}
              names={botLabels(bots)}
              wide
              large
            />
          }
          disabled={disabled}
        />
      }
      title={t("skills.share.question")}
      description={t(
        asked.bot_id === null ? "skills.share.orphan" : "skills.share.owner",
      )}
      note={<SkillLimit skill={asked} />}
      bots={bots}
      owner={asked.bot_id}
      from={from}
      limited={unfit(asked) !== null}
      disabled={disabled}
      onOpen={() => {
        setAsked(skill);
      }}
      onApply={apply}
    />
  );
}
