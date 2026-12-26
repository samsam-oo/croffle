import { BotAvatar } from "../bots/BotAvatar";
import { AvatarStack, ChatAvatar } from "../roster/ChatAvatar";
import { ProfileAvatar } from "./ProfileAvatar";
import type { SharedThread } from "./threads";

/** Only a one-to-one bot conversation has no human peer in its audience. */
export function ThreadAvatar({
  thread,
  large = false,
}: {
  readonly thread: SharedThread;
  readonly large?: boolean;
}) {
  if (thread.directOwner !== undefined && thread.bots !== undefined)
    return <ChatAvatar names={thread.bots} large={large} />;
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
          <BotAvatar name={bot} size={size} />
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
