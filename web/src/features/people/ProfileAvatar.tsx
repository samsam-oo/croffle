import { Pencil } from "lucide-react";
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
    <Button
      variant="ghost"
      aria-label={profile ? "Edit profile" : undefined}
      aria-describedby={profile ? identity : undefined}
      className="
        -mx-2 min-w-0 gap-3 rounded-xl p-2 text-left text-foreground
        max-lg:text-base
      "
      onClick={onClick}
    >
      <ProfileAvatar
        name={person.name}
        avatar={person.avatar}
        size={profile ? "profile" : "lg"}
      />
      <span id={identity} className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2">
          <bdi
            className={cn(
              "truncate",
              profile
                ? "text-lg font-semibold"
                : `
                  text-base
                  max-lg:text-lg
                `,
            )}
          >
            <PlainText text={person.name} strict />
          </bdi>
        </span>{" "}
        <span
          className="
            font-normal wrap-anywhere whitespace-normal text-muted-foreground
          "
        >
          <span className={cn(!showAddress && "sr-only")}>
            {domain ? `${person.username}@${domain}` : handle(person.username)}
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
      {profile ? (
        <span className="flex shrink-0 items-center gap-1 text-muted-foreground">
          <Pencil aria-hidden="true" className="size-4" />
          <span className="max-sm:hidden">Edit</span>
        </span>
      ) : null}
      {children}
    </Button>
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
