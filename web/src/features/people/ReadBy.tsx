import { t, useLocale } from "../../i18n";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  Tooltip,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { quoteText } from "../chat/quoteText";
import { ProfileAvatar } from "./ProfileAvatar";
import type { Readers } from "./roomLog";
import type { SharedThread } from "./threads";
import { memberLabel, type Member, type Message } from "./types";

/** How many people have not read a post yet, beside its time. */
export function UnreadCount({
  count,
  onOpen,
}: {
  readonly count: number;
  readonly onOpen: () => void;
}) {
  useLocale();
  const label = t("people.read.waiting", { count });
  return (
    <Tooltip label={label} placement="under">
      {(trigger) => (
        <Button
          {...trigger}
          variant="ghost"
          size="sm"
          aria-haspopup="dialog"
          onClick={onOpen}
          className="
            -my-2 min-w-0 rounded-full px-2 text-xs font-semibold
            text-foreground tabular-nums
            pointer-coarse:-my-4
          "
        >
          {count}
        </Button>
      )}
    </Tooltip>
  );
}

function People({
  title,
  people,
  members,
  peers,
}: {
  readonly title: string;
  readonly people: readonly Member[];
  readonly members: readonly Member[];
  readonly peers: SharedThread["authors"];
}) {
  return people.length === 0 ? null : (
    <section>
      <h3 className="mb-1 text-sm font-medium text-muted-foreground">
        {title}
      </h3>
      <ul aria-label={title} className="flex flex-col">
        {people.map((member) => (
          <li key={member.id} className="flex items-center gap-3 py-2">
            <ProfileAvatar
              name={memberLabel(member, members)}
              avatar={peers?.find(({ id }) => id === member.id)?.avatar ?? ""}
              size="md"
            />
            <bdi className="min-w-0 truncate text-base">
              <PlainText text={memberLabel(member, members)} strict />
            </bdi>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Who has read a post and who has not. */
export function ReadBy({
  post,
  readers: { read, unread, untold },
  members,
  peers,
  onClose,
}: {
  readonly post: Message;
  readonly readers: Readers;
  readonly members: readonly Member[];
  readonly peers: SharedThread["authors"];
  readonly onClose: () => void;
}) {
  useLocale();
  const of = { members, peers };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t("people.read.title")}</DialogTitle>
          <DialogDescription className="truncate">
            <PlainText text={quoteText(post.text)} strict />
          </DialogDescription>
        </DialogHeader>
        <div className="flex min-h-0 flex-col gap-4 overflow-y-auto">
          <People title={t("people.read.unread")} people={unread} {...of} />
          <People title={t("people.read.read")} people={read} {...of} />
          {untold.length === 0 ? null : (
            <p className="text-sm wrap-anywhere text-muted-foreground">
              <PlainText
                text={t("people.read.untold", {
                  names: untold
                    .map((member) => memberLabel(member, members))
                    .join(", "),
                })}
                strict
              />
            </p>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
