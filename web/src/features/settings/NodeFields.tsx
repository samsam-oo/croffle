import {
  Bot as BotIcon,
  Folder,
  Globe,
  Monitor,
  Plug,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import { useId, type Ref } from "react";

import { Checkbox, cn } from "../../ui";
import type { Bot } from "../connection";
import { BROWSER, FILES, MCP, SCOPES, SCREEN, SHELL } from "../screen/scopes";
import type { Access } from "./mcp";
import { botCount } from "./McpPage";
import { AccessFields } from "./McpServerForm";

/** What the scope bits are called, in their usual order. */
export function scopeNames(scopes: number): string[] {
  return SCOPES.filter(({ bit }) => (scopes & bit) !== 0).map(
    ({ label }) => label,
  );
}

const scopeIcons = {
  [SHELL]: Terminal,
  [FILES]: Folder,
  [SCREEN]: Monitor,
  [BROWSER]: Globe,
  [MCP]: Plug,
};

export function ScopeTags({ scopes }: { readonly scopes: number }) {
  return (
    <span className="block min-w-0 text-balance">
      {SCOPES.map(({ bit, label }) => {
        if ((scopes & bit) === 0) return null;
        const Icon = scopeIcons[bit];
        return (
          <span
            key={bit}
            className="
              my-0.5 mr-1 inline-flex items-center gap-1 rounded-sm bg-input
              px-2 py-1 align-middle text-xs font-medium whitespace-nowrap
              text-foreground
              last:mr-0
            "
          >
            <Icon aria-hidden="true" className="size-4 text-muted-foreground" />
            {label}
          </span>
        );
      })}
    </span>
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
          Bot access
        </span>
        <span className="ml-auto text-xs text-muted-foreground">
          {value === null ? "All bots" : botCount(value.length)}
        </span>
      </div>
      <AccessFields
        selectLabel="Bot access"
        listLabel="Bots"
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
  roomy = false,
}: {
  readonly ref?: Ref<HTMLDivElement>;
  /** A wide access dialog has room for all five permissions in one row. */
  readonly roomy?: boolean;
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
          Permissions
        </span>
        <span className="ml-auto text-xs text-muted-foreground tabular-nums">
          {selected} of {choices.length}
        </span>
      </div>
      <div
        className={cn(
          "grid grid-cols-2 rounded-lg bg-input p-1",
          roomy && choices.length > 3 ? "sm:grid-cols-5" : "sm:grid-cols-3",
        )}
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
