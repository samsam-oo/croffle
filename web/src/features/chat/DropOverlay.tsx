import { Paperclip } from "lucide-react";

import { t } from "../../i18n";

/** Over a chat while files are held over it; it never takes them itself. */
export function DropOverlay() {
  return (
    <div
      data-slot="drop-overlay"
      className="
        pointer-events-none absolute inset-2 z-overlay flex animate-fade-in
        items-center justify-center gap-2 rounded-2xl bg-background/90 text-lg
        font-medium text-foreground outline-2 outline-field-ring outline-dashed
      "
    >
      <Paperclip aria-hidden="true" className="size-5" />
      <p role="status">{t("composer.attach.drop")}</p>
    </div>
  );
}
