import type { ReactNode } from "react";

import { listFormat, t, tx, useLocale } from "../../i18n";
import { cn } from "../../ui";
import { LogItem } from "../chat/LogItem";
import { PlainText } from "../chat/PlainText";
import type { RoomLine } from "./roomRows";
import { memberLabel, type Member } from "./types";

const andList = listFormat();

/** Who joined or left, or what the chat is called now, between its posts. */
export function RoomNote({
  line,
  me,
  members,
  linked,
}: {
  readonly line: RoomLine["line"];
  readonly me: string;
  readonly members: readonly Member[];
  /** The one a link just opened. */
  readonly linked: boolean;
}) {
  useLocale();
  const named = (text: string) => (
    <bdi>
      <PlainText text={text} strict />
    </bdi>
  );
  let words: ReactNode;
  if (line.kind === "renamed") {
    const author = members.find(({ id }) => id === line.author);
    const name = named(line.name);
    words =
      line.author === me
        ? tx("people.line.renamed.you", { name })
        : tx("people.line.renamed", {
            who: named(
              author === undefined ? "" : memberLabel(author, members),
            ),
            name,
          });
  } else if (line.members.some(({ id }) => id === me)) {
    words = t(
      line.kind === "joined"
        ? "people.line.joined.you"
        : "people.line.left.you",
    );
  } else {
    words = tx(
      line.kind === "joined" ? "people.line.joined" : "people.line.left",
      {
        names: named(
          andList(line.members.map((member) => memberLabel(member, members))),
        ),
      },
    );
  }
  return (
    <LogItem
      className="
        mt-6 flex justify-center
        lg:mt-4
      "
    >
      <p
        tabIndex={-1}
        aria-current={linked || undefined}
        className={cn(
          `
            max-w-full rounded-xl px-3 py-0.5 text-center text-xs wrap-anywhere
            text-muted-foreground transition-shadow duration-300
            focus-visible:outline-none
          `,
          linked && "ring-2 ring-primary",
        )}
      >
        {words}
      </p>
    </LogItem>
  );
}
