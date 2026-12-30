import {
  CircleAlert,
  CircleDashed,
  CircleStop,
  LoaderCircle,
} from "lucide-react";

import { t } from "../../i18n";
import { cn } from "../../ui";
import { pictureEnd, pictureReason, triedAccounts } from "./pictures";
import type { Picture } from "./timeline";

/**
 * What a chat shows of a picture its bot makes until there is one: while it is
 * made, the room of a single picture (see `ImageGallery`), which the gallery
 * then takes at the same place and size, filled like the bot's messages; else
 * why there will be none, with the accounts that were tried.
 */
export function PictureNote({
  picture: { state, outcome },
  accounts,
}: {
  readonly picture: Picture;
  /** What each AI account is called, by its ID; without those not known. */
  readonly accounts: ReadonlyMap<number, string>;
}) {
  switch (state) {
    case "making":
      return (
        <div
          role="status"
          data-slot="picture-making"
          className="
            flex aspect-square image-alone max-w-full flex-col items-center
            justify-center gap-2 rounded-xl bg-bubble-other px-3 text-center
            text-sm text-muted-foreground
          "
        >
          <LoaderCircle aria-hidden="true" className="size-5 sign-in-spinner" />
          {t("chat.picture.making")}
        </div>
      );
    case "stopped":
    case "unfinished": {
      const Icon = state === "stopped" ? CircleStop : CircleDashed;
      return (
        <p
          className={cn(
            "flex items-center gap-1 px-1 text-sm text-muted-foreground",
          )}
        >
          <Icon aria-hidden="true" className="size-4 shrink-0" />
          {t(
            state === "stopped"
              ? "chat.picture.stopped"
              : "chat.picture.unfinished",
          )}
        </p>
      );
    }
    case "failed": {
      const end = outcome === null ? null : pictureEnd(outcome);
      const tried = end === null ? null : triedAccounts(end, accounts);
      return (
        <div className="flex items-start gap-2 px-1 text-sm text-destructive">
          <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
          <div className="flex min-w-0 flex-col gap-0.5 wrap-anywhere">
            <p>
              <span className="font-medium">{t("chat.picture.failed")}</span>
              {" · "}
              {pictureReason(end?.why ?? "")}
            </p>
            {tried === null ? null : (
              <p className="text-xs text-muted-foreground">
                {t("chat.picture.triedAll", { accounts: tried })}
              </p>
            )}
          </div>
        </div>
      );
    }
  }
}
