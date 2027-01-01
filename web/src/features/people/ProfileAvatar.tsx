import { ChevronRight, Pencil } from "lucide-react";
import { useId, type ReactNode } from "react";

import { t } from "../../i18n";
import { Button, cn, menuTrigger, type MenuEvent } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { isListSize, LIST_SIZES, type ListSize } from "../bots/listSizes";
import { handle } from "./address";
import type { User } from "./types";

type Person = Pick<User, "name" | "username" | "avatar" | "status">;

/** A profile never loads a picture from another site. */
export function ProfileAvatar({
  name,
  avatar,
  size = "md",
}: Pick<Person, "name" | "avatar"> & {
  readonly size?:
    "sm" | "md" | "lg" | "profile" | "xl" | "thread" | "row" | ListSize;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex shrink-0 items-center justify-center overflow-hidden rounded-full
          bg-secondary font-semibold text-secondary-foreground select-none
        `,
        size === "sm" && "h-5 w-5 text-xs",
        size === "md" && "h-8 w-8 text-base",
        // Beside messages, as BotAvatar's.
        size === "thread" &&
          `
            h-8 w-8 text-base
            lg:h-6 lg:w-6 lg:text-xs
          `,
        size === "lg" && "h-10 w-10 text-lg",
        size === "profile" && "h-12 w-12 text-xl",
        size === "xl" && "h-20 w-20 text-3xl",
        size === "row" && "avatar-row text-base",
        isListSize(size) &&
          cn(LIST_SIZES[size], size === "list" ? "text-base" : "text-xs"),
      )}
    >
      {/^data:image\/(?:jpeg|png);base64,/.test(avatar) ? (
        <img alt="" src={avatar} className="h-full w-full object-cover" />
      ) : (
        (/[\p{L}\p{N}]/u.exec(name)?.[0]?.toUpperCase() ?? "?")
      )}
    </span>
  );
}

export function PersonRow({
  person,
  profile = false,
  showAddress = true,
  desktopActions = false,
  domain,
  onClick,
  onMenu,
  trailing,
}: {
  readonly person: Person;
  readonly profile?: boolean;
  readonly showAddress?: boolean;
  readonly desktopActions?: boolean;
  readonly domain?: string | null | undefined;
  readonly onClick: () => void;
  readonly onMenu?: (event: MenuEvent) => void;
  readonly trailing?: ReactNode;
}) {
  const identity = useId();
  return (
    <div className="flex min-h-16 min-w-0 flex-1 gap-3">
      <Button
        variant="ghost"
        aria-label={profile ? t("people.profile.edit") : undefined}
        aria-describedby={profile ? identity : undefined}
        className="
          -mx-3 min-w-0 flex-1 gap-3 rounded-xl px-3 py-2 text-left
          text-foreground
          data-held:select-none
          max-lg:text-base
        "
        onClick={onClick}
        {...(onMenu && menuTrigger(onMenu))}
      >
        <ProfileAvatar name={person.name} avatar={person.avatar} size="lg" />
        <span id={identity} className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex items-center gap-2">
            <bdi
              className={cn(
                `
                  truncate text-base
                  max-lg:text-lg
                `,
                profile && "font-semibold",
              )}
            >
              <PlainText text={person.name} strict />
            </bdi>
            {profile && trailing ? (
              <Pencil
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            ) : null}
          </span>{" "}
          <span
            className={cn(
              `
                font-normal wrap-anywhere whitespace-normal
                text-muted-foreground
              `,
              !showAddress && !person.status && "sr-only",
            )}
          >
            <span
              className={cn(
                !showAddress && person.status !== "" && "sr-only",
                profile && "inline-block max-w-full truncate align-bottom",
              )}
            >
              {domain
                ? `${person.username}@${domain}`
                : handle(person.username)}
            </span>
            {person.status !== "" ? (
              <>
                {showAddress ? " · " : " "}
                <bdi>
                  <PlainText text={person.status} />
                </bdi>
              </>
            ) : null}
          </span>
        </span>
        {!trailing ? (
          <span
            className={cn(
              `
                flex w-12 shrink-0 items-center justify-center
                text-muted-foreground
              `,
              desktopActions && "lg:hidden",
            )}
          >
            {profile ? (
              <Pencil aria-hidden="true" className="size-4" />
            ) : (
              <ChevronRight aria-hidden="true" className="size-4" />
            )}
          </span>
        ) : null}
      </Button>
      {trailing ? (
        <div className="flex w-12 shrink-0 items-center justify-center">
          {trailing}
        </div>
      ) : null}
    </div>
  );
}

export function PersonHeading({ person }: { readonly person: Person }) {
  return (
    <div
      className="
        flex flex-col items-center gap-1 py-3 text-center wrap-anywhere
      "
    >
      <ProfileAvatar name={person.name} avatar={person.avatar} size="xl" />
      <h3 className="mt-2 text-xl font-semibold tracking-tight">
        <bdi>
          <PlainText text={person.name} strict />
        </bdi>
      </h3>
      <p dir="ltr" className="text-base text-muted-foreground">
        {handle(person.username)}
      </p>
      {person.status !== "" ? (
        <p className="mt-1">
          <bdi>
            <PlainText text={person.status} />
          </bdi>
        </p>
      ) : null}
    </div>
  );
}
