import { BotAvatar } from "../bots/BotAvatar";
import { AvatarStack, ChatAvatar } from "../roster/ChatAvatar";
import { ProfileAvatar } from "./ProfileAvatar";
import type { SharedThread } from "./threads";

/** In direct chats the friend shares the bots but isn't a participant. */
export function ThreadAvatar({
  thread,
  large = false,
}: {
  readonly thread: SharedThread;
  readonly large?: boolean;
}) {
  if (thread.directOwner !== undefined && thread.bots !== undefined)
    return (
      <ChatAvatar names={thread.bots} botIds={thread.botIds} large={large} />
    );
  const { peers } = thread;
  const bot = thread.bots?.[0];
  const first = peers?.[0];
  const second = peers?.[1];
  const paired = bot !== undefined || second !== undefined;
  const size = large ? (paired ? "md" : "lg") : "sm";
  return (
    <AvatarStack
      large={large}
      first={
        <ProfileAvatar
          name={first?.name ?? thread.title}
          avatar={first?.avatar ?? thread.avatar}
          size={size}
        />
      }
      second={
        bot !== undefined ? (
          <BotAvatar name={bot} botId={thread.botIds?.[0]} size={size} />
        ) : second !== undefined ? (
          <ProfileAvatar
            name={second.name}
            avatar={second.avatar}
            size={size}
          />
        ) : undefined
      }
    />
  );
}
