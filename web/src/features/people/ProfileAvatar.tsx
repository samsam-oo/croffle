import { Pencil } from "lucide-react";
import type { ReactNode } from "react";

import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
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
  onClick,
  children,
}: {
  readonly person: Person;
  readonly profile?: boolean;
  readonly onClick: () => void;
  readonly children?: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      className="-mx-2 gap-3 rounded-xl p-2 text-left text-foreground"
      onClick={onClick}
    >
      <ProfileAvatar
        name={person.name}
        avatar={person.avatar}
        size={profile ? "profile" : "lg"}
      />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2">
          <bdi
            className={cn(
              "truncate",
              profile ? "text-lg font-semibold" : "text-base",
            )}
          >
            <PlainText text={person.name} strict />
          </bdi>
          {profile ? (
            <>
              <Pencil
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
              <span className="sr-only">Edit profile</span>
            </>
          ) : null}
        </span>
        <span className="truncate font-normal text-muted-foreground">
          @{person.username}
          {person.status !== "" ? (
            <>
              {" · "}
              <bdi>
                <PlainText text={person.status} />
              </bdi>
            </>
          ) : null}
        </span>
      </span>
      {children}
    </Button>
  );
}

export function PersonHeading({ person }: { readonly person: Person }) {
  return (
    <div className="flex flex-col items-center gap-1 text-center wrap-anywhere">
      <ProfileAvatar name={person.name} avatar={person.avatar} size="xl" />
      <h3 className="mt-2 text-xl font-semibold">
        <bdi>
          <PlainText text={person.name} strict />
        </bdi>
      </h3>
      <p className="text-muted-foreground">@{person.username}</p>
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
