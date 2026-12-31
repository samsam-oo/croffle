import { useId, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Choice,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsSelect,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { Problem } from "../settings/Problem";
import {
  conflictOf,
  demoteSkill,
  isConflict,
  setSkillVisibility,
  skillProblem,
  type Skill,
  type SkillVisibility,
} from "./api";

/** Explicit scope choices. Selecting every current bot never selects future bots. */
export function SkillScopeChoices({
  visibility,
  botIds,
  bots,
  owner,
  disabled,
  onChange,
}: {
  /** Null until one is chosen. */
  readonly visibility: SkillVisibility | null;
  readonly botIds: readonly number[];
  readonly bots: readonly Bot[];
  /** Null once it is deleted, or `each` for several skills with their own. */
  readonly owner: number | "each" | null;
  readonly disabled: boolean;
  readonly onChange: (
    visibility: SkillVisibility,
    botIds: readonly number[],
  ) => void;
}) {
  const id = useId();
  const names = botLabels(bots);
  const ownerName =
    owner === "each"
      ? t("skills.eachBot.hint")
      : ((owner === null ? undefined : names.get(owner)) ??
        t("skills.ownerRemoved"));
  return (
    <fieldset className="flex min-w-0 flex-col gap-3" disabled={disabled}>
      <legend className="mb-3 text-sm font-medium">
        {t("skills.sharing.question")}
      </legend>
      <div
        className="
          grid gap-2
          sm:grid-cols-3
        "
      >
        {(["owner", "selected", "all"] as const).map((scope) => (
          <Choice
            key={scope}
            type="radio"
            name={`${id}-scope`}
            checked={visibility === scope}
            label={t(
              scope === "owner"
                ? owner === "each"
                  ? "skills.eachBot"
                  : "skills.thisBot"
                : scope === "selected"
                  ? "skills.selectedBots"
                  : "skills.allBots",
            )}
            detail={
              scope === "owner"
                ? ownerName
                : t(
                    scope === "selected"
                      ? "skills.selectedBots.hint"
                      : "skills.allBots.hint",
                  )
            }
            className="border border-border"
            onCheckedChange={() => {
              onChange(scope, botIds);
            }}
          />
        ))}
      </div>
      {visibility === "selected" ? (
        <>
          <div className="grid grid-cols-2 gap-2">
            {bots.map((bot) => (
              <Choice
                key={bot.id}
                type="checkbox"
                label={names.get(bot.id) ?? bot.name}
                media={<BotAvatar name={bot.name} botId={bot.id} size="sm" />}
                checked={bot.id === owner || botIds.includes(bot.id)}
                disabled={disabled || bot.id === owner}
                className="border border-border"
                onCheckedChange={(checked) => {
                  onChange(
                    "selected",
                    checked
                      ? [...botIds, bot.id]
                      : botIds.filter((id) => id !== bot.id),
                  );
                }}
              />
            ))}
          </div>
          <p className="text-xs text-muted-foreground">
            {t("skills.selectedBots.detail")}
          </p>
        </>
      ) : null}
    </fieldset>
  );
}

/** Changes only reach, keeping the exact version and activation. */
export function SkillSharing({
  engineKey,
  skill,
  bots,
  disabled,
  fit,
  onChanged,
  onStale,
}: {
  readonly engineKey: string;
  readonly skill: Skill;
  readonly bots: readonly Bot[];
  readonly disabled: boolean;
  readonly fit: boolean;
  readonly onChanged: (skill: Skill) => void;
  readonly onStale: () => void;
}) {
  const scope = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  const [chosen, setChosen] = useState<number | null>(null);
  const [asked, setAsked] = useState<Skill | null>(null);
  const [askedVisibility, setAskedVisibility] = useState<"owner" | "all">(
    "owner",
  );
  const [stale, setStale] = useState(false);
  const names = botLabels(bots);
  const target = [chosen, skill.bot_id, bots[0]?.id].find(
    (id): id is number => typeof id === "number" && names.has(id),
  );
  const id = useId();
  const save = async (
    visibility: SkillVisibility,
    ids: readonly number[],
    from = skill,
  ) => {
    if (busy || disabled || (!fit && visibility !== "owner")) return;
    setBusy(true);
    setFailure(null);
    try {
      const next =
        visibility === "owner" && target !== undefined
          ? await demoteSkill(engineKey, from, target)
          : await setSkillVisibility(
              engineKey,
              from,
              visibility,
              visibility === "selected" ? ids : undefined,
            );
      setAsked(null);
      onChanged(next);
    } catch (error) {
      if (isConflict(error)) {
        const conflict = await conflictOf(engineKey, from);
        setFailure(
          conflict.taken
            ? visibility === "owner"
              ? "skills.problem.botName"
              : "skills.problem.name"
            : "skills.problem.changed",
        );
        if (!conflict.taken) {
          setStale(true);
          onStale();
        }
      } else setFailure(skillProblem(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div ref={scope} className="flex min-w-0 flex-col gap-3" aria-busy={busy}>
      <SkillScopeChoices
        visibility={skill.visibility}
        botIds={skill.bot_ids ?? []}
        bots={bots}
        owner={skill.bot_id}
        disabled={disabled || busy || (!fit && skill.visibility === "owner")}
        onChange={(visibility, ids) => {
          if (
            (visibility === "owner" && skill.shared) ||
            (visibility === "all" && skill.visibility !== "all")
          ) {
            setFailure(null);
            setStale(false);
            setAskedVisibility(visibility === "owner" ? "owner" : "all");
            setAsked(skill);
          } else void save(visibility, ids);
        }}
      />
      {asked === null ? (
        <Problem>{failure === null ? null : t(failure)}</Problem>
      ) : null}
      <Dialog
        open={asked !== null}
        onOpenChange={(open) => {
          if (!open && !busy) {
            setAsked(null);
            setFailure(null);
          }
        }}
      >
        <DialogContent
          closeDisabled={busy}
          closeLabel={t("common.close")}
          aria-busy={busy}
          onKeyDown={(event) => {
            event.stopPropagation();
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            scope.current
              ?.querySelector<HTMLInputElement>('input[type="radio"]:checked')
              ?.focus();
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {t(
                askedVisibility === "owner"
                  ? "skills.demote.question"
                  : "skills.promote.question",
              )}
            </DialogTitle>
            <DialogDescription>
              {t(
                askedVisibility === "owner"
                  ? "skills.demote.detail"
                  : "skills.promote.detail",
              )}
            </DialogDescription>
          </DialogHeader>
          {askedVisibility === "owner" ? (
            <div className="flex flex-col gap-1">
              <label htmlFor={id} className="text-sm font-medium">
                {t("skills.bot")}
              </label>
              <SettingsSelect
                id={id}
                value={target ?? ""}
                disabled={busy}
                options={[...names].map(([value, label]) => ({ value, label }))}
                onValueChange={(value) => {
                  setChosen(Number(value));
                }}
              />
            </div>
          ) : null}
          <Problem>{failure === null ? null : t(failure)}</Problem>
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="secondary" disabled={busy}>
                {t("skills.cancel")}
              </Button>
            </DialogClose>
            <Button
              disabled={
                disabled ||
                busy ||
                stale ||
                (askedVisibility === "owner" && target === undefined)
              }
              onClick={() => {
                if (asked !== null) void save(askedVisibility, [], asked);
              }}
            >
              {t(
                askedVisibility === "owner"
                  ? "skills.demote.confirm"
                  : "skills.promote",
              )}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
