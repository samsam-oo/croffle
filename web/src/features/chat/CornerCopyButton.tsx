import { Check, Copy } from "lucide-react";

import { useT, type PlainKey } from "../../i18n";
import { Button, Tooltip, useCopy } from "../../ui";

/**
 * A button in the top right corner of the block around it, named `label`. A
 * press runs `copy`, which tells whether that worked, and the button says so
 * for a moment.
 */
export function CornerCopyButton({
  label,
  copy,
}: {
  readonly label: PlainKey;
  /** Called right in the click, which browsers ask for. */
  readonly copy: () => Promise<boolean>;
}) {
  // What `Markdown` draws is cached, so the language comes from here.
  const t = useT();
  const { copied, press, feedback } = useCopy(copy);
  return (
    <>
      <Tooltip
        label={t(label)}
        align="end"
        className="
          absolute top-0.5 right-0.5
          pointer-coarse:top-0 pointer-coarse:right-0
        "
      >
        {(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            size="icon"
            // A tint of the block's own, which lies on either bubble.
            className="
              hover:bg-current/10
              active:bg-current/20
            "
            onClick={press}
          >
            {copied ? (
              <Check aria-hidden="true" className="size-4" />
            ) : (
              <Copy aria-hidden="true" className="size-4" />
            )}
          </Button>
        )}
      </Tooltip>
      {feedback}
    </>
  );
}
