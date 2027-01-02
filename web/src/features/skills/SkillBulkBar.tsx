import { Moon, Power, Trash2, Users, X, type LucideIcon } from "lucide-react";
import { useState } from "react";

import { t } from "../../i18n";
import { Button, cn, ConfirmDialog, type ButtonProps } from "../../ui";
import type { Bot } from "../connection";
import type { SkillBatch } from "./api";
import { ShareDialog } from "./SkillShare";

/** One thing to do with all chosen skills; its text goes below on a phone. */
function Action({
  icon: Icon,
  label,
  wide,
  ...props
}: Omit<ButtonProps, "variant" | "size" | "className" | "children"> & {
  readonly icon: LucideIcon;
  readonly label: string;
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
      {label}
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
    <ConfirmDialog
      open={open}
      onOpenChange={setOpen}
      trigger={
        <Action
          icon={Trash2}
          label={t("skills.delete")}
          wide={wide}
          disabled={disabled}
        />
      }
      title={t("skills.bulk.delete.question", { count })}
      description={t("skills.bulk.delete.detail")}
      confirm={t("skills.delete")}
      destructive
      disabled={disabled}
      onConfirm={() => {
        setOpen(false);
        onRun({ action: "delete" });
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
    />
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
      <ShareDialog
        trigger={
          <Action
            icon={Users}
            label={t("skills.share")}
            wide={wide}
            disabled={disabled}
          />
        }
        title={t("skills.share.question.many", { count })}
        description={t("skills.share.many")}
        bots={bots}
        owner="each"
        from={null}
        disabled={disabled}
        onApply={(audience) => {
          onRun({ action: "visibility", ...audience });
          return Promise.resolve(null);
        }}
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
