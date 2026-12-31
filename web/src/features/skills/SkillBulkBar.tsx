import { Moon, Power, Trash2, Users, X, type LucideIcon } from "lucide-react";
import { useState } from "react";

import { t } from "../../i18n";
import {
  Button,
  cn,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  type ButtonProps,
} from "../../ui";
import type { Bot } from "../connection";
import type { SkillBatch, SkillVisibility } from "./api";
import { SkillScopeChoices } from "./SkillSharing";

/** One thing to do with all chosen skills; its text goes below on a phone. */
function Action({
  icon: Icon,
  label,
  short = label,
  wide,
  ...props
}: Omit<ButtonProps, "variant" | "size" | "className" | "children"> & {
  readonly icon: LucideIcon;
  readonly label: string;
  readonly short?: string;
  readonly wide: boolean;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      aria-label={label}
      className={cn(
        `
          text-primary-foreground
          hover:bg-primary-foreground/20 hover:text-primary-foreground
          focus-visible:outline-primary-foreground
          active:bg-primary-foreground/20 active:text-primary-foreground
        `,
        wide
          ? "gap-2 rounded-full bg-primary-foreground/10 text-sm"
          : "flex-col rounded-lg px-2 py-2",
      )}
      {...props}
    >
      <Icon aria-hidden="true" className={cn(wide ? "size-4" : "size-5")} />
      {wide ? label : short}
    </Button>
  );
}

/** Asks before it deletes them all. */
function Delete({
  count,
  disabled,
  wide,
  onRun,
}: {
  readonly count: number;
  readonly disabled: boolean;
  readonly wide: boolean;
  readonly onRun: (batch: SkillBatch) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Action
          icon={Trash2}
          label={t("skills.delete")}
          wide={wide}
          disabled={disabled}
        />
      </DialogTrigger>
      <DialogContent
        closeLabel={t("common.close")}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {t("skills.bulk.delete.question", { count })}
          </DialogTitle>
          <DialogDescription>
            {t("skills.bulk.delete.detail")}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">{t("skills.cancel")}</Button>
          </DialogClose>
          <Button
            variant="destructive"
            disabled={disabled}
            onClick={() => {
              setOpen(false);
              onRun({ action: "delete" });
            }}
          >
            {t("skills.delete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Chooses anew which bots use them; what each has now is not shown. */
function ChangeBots({
  count,
  bots,
  disabled,
  wide,
  onRun,
}: {
  readonly count: number;
  readonly bots: readonly Bot[];
  readonly disabled: boolean;
  readonly wide: boolean;
  readonly onRun: (batch: SkillBatch) => void;
}) {
  const [open, setOpen] = useState(false);
  const [visibility, setVisibility] = useState<SkillVisibility | null>(null);
  const [botIds, setBotIds] = useState<readonly number[]>([]);
  const live = botIds.filter((id) => bots.some((bot) => bot.id === id));
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) {
          setVisibility(null);
          setBotIds([]);
        }
      }}
    >
      <DialogTrigger asChild>
        <Action
          icon={Users}
          label={t("skills.bulk.bots")}
          short={t("skills.bulk.bots.short")}
          wide={wide}
          disabled={disabled}
        />
      </DialogTrigger>
      <DialogContent
        closeLabel={t("common.close")}
        className="mcp-dialog-width"
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t("skills.bulk.bots")}</DialogTitle>
          <DialogDescription>
            {t("skills.bulk.bots.detail", { count })}
          </DialogDescription>
        </DialogHeader>
        <SkillScopeChoices
          visibility={visibility}
          botIds={botIds}
          bots={bots}
          owner="each"
          disabled={disabled}
          onChange={(next, ids) => {
            setVisibility(next);
            setBotIds(ids);
          }}
        />
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">{t("skills.cancel")}</Button>
          </DialogClose>
          <Button
            disabled={
              disabled ||
              visibility === null ||
              (visibility === "selected" && live.length === 0)
            }
            onClick={() => {
              if (visibility === null) return;
              setOpen(false);
              onRun({
                action: "visibility",
                ...(visibility === "selected"
                  ? { visibility, bot_ids: live }
                  : { visibility }),
              });
            }}
          >
            {t("skills.bulk.bots.apply")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What to do with all chosen skills at once. */
export function SkillBulkBar({
  count,
  bots,
  wide,
  online,
  busy,
  onRun,
  onClear,
}: {
  readonly count: number;
  readonly bots: readonly Bot[];
  readonly wide: boolean;
  readonly online: boolean;
  readonly busy: boolean;
  readonly onRun: (batch: SkillBatch) => void;
  readonly onClear: () => void;
}) {
  const disabled = busy || !online;
  return (
    <div
      role="group"
      aria-label={t("skills.bulk")}
      aria-busy={busy}
      className={cn(
        `
          pointer-events-auto flex max-w-full items-center gap-1 bg-primary p-2
          text-sm text-primary-foreground shadow-md
        `,
        wide ? "rounded-full pl-5" : "w-full justify-between rounded-2xl pl-4",
      )}
    >
      <span
        className={cn(
          "font-semibold whitespace-nowrap tabular-nums",
          wide && "mr-3",
        )}
      >
        {t("skills.bulk.count", { count })}
      </span>
      <Action
        icon={Power}
        label={t("skills.bulk.enable")}
        wide={wide}
        disabled={disabled}
        onClick={() => {
          onRun({ action: "enable" });
        }}
      />
      <Action
        icon={Moon}
        label={t("skills.bulk.disable")}
        wide={wide}
        disabled={disabled}
        onClick={() => {
          onRun({ action: "disable" });
        }}
      />
      <ChangeBots
        count={count}
        bots={bots}
        disabled={disabled}
        wide={wide}
        onRun={onRun}
      />
      <Delete count={count} disabled={disabled} wide={wide} onRun={onRun} />
      <Button
        variant="ghost"
        size="icon"
        aria-label={t("skills.bulk.clear")}
        title={t("skills.bulk.clear")}
        disabled={busy}
        className="
          text-primary-foreground
          hover:bg-primary-foreground/20 hover:text-primary-foreground
          focus-visible:outline-primary-foreground
          active:bg-primary-foreground/20 active:text-primary-foreground
        "
        onClick={onClear}
      >
        <X aria-hidden="true" className="size-4" />
      </Button>
    </div>
  );
}
