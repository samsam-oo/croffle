import { ChevronRight, Pencil } from "lucide-react";
import { useId, type ReactNode } from "react";

import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { handle } from "./address";
import type { User } from "./types";

type Person = Pick<User, "name" | "username" | "avatar" | "status">;

/** A profile never loads a picture from another site. */
export function ProfileAvatar({
  name,
  avatar,
  size = "md",
}: Pick<Person, "name" | "avatar"> & {
  readonly size?: "sm" | "md" | "lg" | "profile" | "xl";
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
        size === "lg" && "h-10 w-10 text-lg",
        size === "profile" && "h-12 w-12 text-xl",
        size === "xl" && "h-20 w-20 text-3xl",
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
  domain,
  onClick,
  children,
}: {
  readonly person: Person;
  readonly profile?: boolean;
  readonly showAddress?: boolean;
  readonly domain?: string | null | undefined;
  readonly onClick: () => void;
  readonly children?: ReactNode;
}) {
  const identity = useId();
  return (
    <div className="grid min-w-0 step-columns gap-x-3">
      <Button
        variant="ghost"
        aria-label={profile ? "Edit profile" : undefined}
        aria-describedby={profile ? identity : undefined}
        className="
          col-span-full grid min-w-0 grid-cols-subgrid gap-3 rounded-xl px-0
          py-2 text-left text-foreground
          max-lg:text-base
        "
        onClick={onClick}
      >
        <ProfileAvatar name={person.name} avatar={person.avatar} size="lg" />
        <span id={identity} className="flex min-w-0 flex-col gap-0.5">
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
          </bdi>{" "}
          <span
            className="
              font-normal wrap-anywhere whitespace-normal text-muted-foreground
            "
          >
            <span
              className={cn(
                !showAddress && "sr-only",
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
        <span
          className="
            flex h-8 min-w-8 items-center justify-center gap-1
            text-muted-foreground
            pointer-coarse:h-12 pointer-coarse:min-w-12
          "
        >
          {profile ? (
            <>
              <Pencil aria-hidden="true" className="size-4" />
              <span className="max-sm:hidden">Edit</span>
            </>
          ) : (
            <ChevronRight aria-hidden="true" className="size-4" />
          )}
        </span>
      </Button>
      {children}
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
