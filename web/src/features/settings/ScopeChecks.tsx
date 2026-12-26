import { useId } from "react";

import { Checkbox, cn } from "../../ui";
import { CHAT, scopeDetails, scopeLabels } from "./connect";

/**
 * One checkbox per permission in `scopes`, with what allowing it gives away
 * where that is not plain from its name. Chatting with the bot comes first
 * and stands out: it is what most apps are connected for, and it gives away
 * the most. For a labelled group.
 */
export function ScopeChecks({
  scopes,
  allowed,
  disabled = false,
  onChange,
}: {
  readonly scopes: readonly string[];
  readonly allowed: readonly string[];
  readonly disabled?: boolean | undefined;
  /** Called with everything allowed after a change, in `scopes` order. */
  readonly onChange: (allowed: string[]) => void;
}) {
  const detailsId = useId();
  const shown = scopes.includes(CHAT)
    ? [CHAT, ...scopes.filter((scope) => scope !== CHAT)]
    : scopes;
  return shown.map((scope) => {
    const detail = scopeDetails[scope];
    const detailId = `${detailsId}-${scope}`;
    const chat = scope === CHAT;
    const tone = chat ? "text-foreground" : "text-muted-foreground";
    return (
      <div
        key={scope}
        className={cn(
          "flex max-w-full flex-col items-start",
          chat && "mb-2 rounded-xl bg-warning/10 px-3 py-2",
        )}
      >
        <Checkbox
          label={scopeLabels[scope] ?? scope}
          checked={allowed.includes(scope)}
          disabled={disabled}
          aria-describedby={detail === undefined ? undefined : detailId}
          onCheckedChange={(checked) => {
            onChange(
              scopes.filter((other) =>
                other === scope ? checked : allowed.includes(other),
              ),
            );
          }}
        />
        {detail === undefined ? null : typeof detail === "string" ? (
          <p id={detailId} className={cn("pb-1 pl-8 text-xs", tone)}>
            {detail}
          </p>
        ) : (
          <ul
            id={detailId}
            className={cn(
              "flex list-disc flex-col gap-1 pb-1 pl-12 text-xs",
              tone,
            )}
          >
            {detail.map((point) => (
              <li key={point}>{point}</li>
            ))}
          </ul>
        )}
      </div>
    );
  });
}
