import { t } from "../../i18n";
import { Button } from "../../ui";

/**
 * An inline save or load failure under the setting it belongs to, with a
 * retry when the same request may simply be sent again.
 */
export function Problem({
  id,
  children,
  onRetry,
}: {
  /** Element ID of the text, for the field it describes. */
  readonly id?: string | undefined;
  readonly children: string | null;
  readonly onRetry?: (() => void) | undefined;
}) {
  if (children === null) {
    return null;
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      <p id={id} role="alert" className="text-sm text-destructive">
        {children}
      </p>
      {onRetry === undefined ? null : (
        <Button variant="outline" size="sm" onClick={onRetry}>
          {t("common.tryAgain")}
        </Button>
      )}
    </div>
  );
}
