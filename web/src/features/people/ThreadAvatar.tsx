import { BotAvatar } from "../bots/BotAvatar";
import { listSize } from "../bots/listSizes";
import { AvatarStack, ChatAvatar, type Work } from "../roster/ChatAvatar";
import { ProfileAvatar } from "./ProfileAvatar";
import type { SharedThread } from "./threads";

/** In direct chats the friend shares the bots but isn't a participant. */
export function ThreadAvatar({
  thread,
  large = false,
  list = false,
  alive = false,
  work,
}: {
  readonly thread: SharedThread;
  readonly large?: boolean;
  /** In a row of the chat list; see `ChatAvatar`. */
  readonly list?: boolean;
  /** Whether its bots move. */
  readonly alive?: boolean;
  /** What goes on in the chat; see `ChatAvatar`. */
  readonly work?: Work | undefined;
}) {
  if (thread.directOwner !== undefined && thread.bots !== undefined)
    return (
      <ChatAvatar
        names={thread.bots}
        botIds={thread.botIds}
        large={large}
        list={list}
        alive={alive}
        work={work}
      />
    );
  const { peers } = thread;
  const bot = thread.bots?.[0];
  const first = peers?.[0];
  const second = peers?.[1];
  const paired = bot !== undefined || second !== undefined;
  const size = list ? listSize(large, paired) : large && !paired ? "md" : "sm";
  return (
    <AvatarStack
      large={large}
      list={list}
      first={
        <ProfileAvatar
          name={first?.name ?? thread.title}
          avatar={first?.avatar ?? thread.avatar}
          size={size}
        />
      }
      second={
        bot !== undefined ? (
          <BotAvatar
            name={bot}
            botId={thread.botIds?.[0]}
            size={size}
            alive={alive}
          />
        ) : second !== undefined ? (
          <ProfileAvatar
            name={second.name}
            avatar={second.avatar}
            size={size}
          />
        ) : undefined
      }
      work={work}
    />
  );
}
