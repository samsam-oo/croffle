import { Globe } from "lucide-react";

import { t } from "../../i18n";
import { ViewerNotice } from "../screen/Monitor";

/**
 * What the browser shows in place of an empty page: a blank tab is a plain
 * white picture, which looks broken. It covers the picture it lies on and lets
 * every press through to it. Whether the page is empty is the caller's to
 * know: `about:blank` alone does not say so, as a page that opened it may have
 * written to it.
 */
export function BlankStart({
  held,
}: {
  /** The user has control, and with it the address. */
  readonly held: boolean;
}) {
  return (
    <div className="pointer-events-none absolute inset-0 flex flex-col">
      <ViewerNotice
        icon={
          <Globe
            aria-hidden="true"
            className="size-6 shrink-0 text-muted-foreground"
          />
        }
        title={t("browser.newTab")}
      >
        <p className="text-xs text-muted-foreground">
          {t(held ? "browser.blank.enter" : "browser.blank.none")}
        </p>
      </ViewerNotice>
    </div>
  );
}
