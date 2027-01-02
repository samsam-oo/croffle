import { Bot as BotIcon, ShieldCheck } from "lucide-react";
import { useId, type Ref } from "react";

import { t } from "../../i18n";
import { Checkbox } from "../../ui";
import type { Bot } from "../connection";
import { SCOPES } from "../screen/scopes";
import type { Access } from "./mcp";
import { botCount } from "./McpPage";
import { AccessFields } from "./McpServerForm";

/** What the scope bits are called, in their usual order. */
export function scopeNames(scopes: number): string[] {
  return SCOPES.filter(({ bit }) => (scopes & bit) !== 0).map(
    ({ label }) => label,
  );
}

/** The bots that may use a node, chosen with its scopes and saved with them. */
export function BotChoices({
  value,
  bots,
  labels,
  disabled,
  onChange,
}: {
  readonly value: Access;
  readonly bots: readonly Pick<Bot, "id" | "name">[];
  readonly labels: ReadonlyMap<number, string>;
  readonly disabled: boolean;
  readonly onChange: (value: Access) => void;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div className="flex items-center gap-2">
        <BotIcon aria-hidden="true" className="size-4 text-muted-foreground" />
        <span className="text-sm font-semibold text-foreground">
          {t("nodes.bots.access")}
        </span>
        <span className="ml-auto text-xs text-muted-foreground">
          {value === null ? t("nodes.bots.all") : botCount(value.length)}
        </span>
      </div>
      <AccessFields
        selectLabel={t("nodes.bots.access")}
        listLabel={t("nodes.bots")}
        access={value}
        bots={bots}
        labels={labels}
        disabled={disabled}
        preserveUnknown
        onChange={onChange}
      />
    </div>
  );
}

/** The scopes in `offered`, each a checkbox. */
export function ScopeChoices({
  ref,
  offered,
  value,
  onChange,
  disabled,
}: {
  readonly ref?: Ref<HTMLDivElement>;
  readonly offered: number;
  readonly value: number;
  readonly onChange: (value: number) => void;
  readonly disabled: boolean;
}) {
  const labelId = useId();
  const choices = SCOPES.filter(({ bit }) => (offered & bit) !== 0);
  const selected = choices.reduce(
    (count, { bit }) => count + Number((value & bit) !== 0),
    0,
  );
  return (
    <div
      ref={ref}
      tabIndex={ref === undefined ? undefined : -1}
      role="group"
      aria-labelledby={labelId}
      className="flex min-w-0 flex-col gap-2"
    >
      <div className="flex items-center gap-2">
        <ShieldCheck
          aria-hidden="true"
          className="size-4 text-muted-foreground"
        />
        <span id={labelId} className="text-sm font-semibold text-foreground">
          {t("nodes.permissions")}
        </span>
        <span className="ml-auto text-xs text-muted-foreground tabular-nums">
          {t("nodes.permissions.chosen", { selected, total: choices.length })}
        </span>
      </div>
      <div
        className="
          grid grid-cols-2 rounded-lg bg-input p-1
          sm:grid-cols-3
        "
      >
        {choices.map(({ bit, label }) => (
          <Checkbox
            key={bit}
            label={label}
            checked={(value & bit) !== 0}
            disabled={disabled}
            className="
              gap-2 px-2
              enabled:hover:bg-secondary
            "
            onCheckedChange={(checked) => {
              onChange(checked ? value | bit : value & ~bit);
            }}
          />
        ))}
      </div>
    </div>
  );
}
