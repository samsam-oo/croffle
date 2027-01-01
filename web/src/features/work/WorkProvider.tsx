import {
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { useT } from "../../i18n";
import type { Engine } from "../connection";
import { JobsContext } from "../jobs/useJobs";
import { botLabels } from "../labels";
import { chatTitle } from "../roster/explorer";
import { WorkStore } from "./store";
import { WorkContext, type WorkAccess } from "./useWork";
import { WorkViews } from "./views";

const never = () => () => undefined;

/**
 * Knows the coding sessions of the paired engine for everything inside. They
 * are asked for only once the engine said that it has them, with what runs in
 * the background: an older one would end the connection over the question.
 * Inside a `JobsProvider`.
 */
export function WorkProvider({
  engine: { key, status, bots, tree },
  children,
}: {
  readonly engine: Pick<Engine, "key" | "status" | "bots" | "tree">;
  readonly children: ReactNode;
}) {
  const t = useT();
  const jobs = useContext(JobsContext);
  const coding = useSyncExternalStore(
    jobs?.subscribe ?? never,
    jobs?.coding ?? (() => false),
  );
  // Another store after one that had them, so that nothing of it stays.
  const store = useMemo(() => new WorkStore(coding ? key : ""), [key, coding]);
  const [views] = useState(() => new WorkViews());
  const online = status === "online" && key !== "";
  const live = online && coding;
  useEffect(() => (live ? store.connect() : undefined), [store, live]);
  const access = useMemo<WorkAccess>(() => {
    const names = botLabels(bots);
    return {
      store,
      views,
      coding,
      online,
      chatTitle: (chatId) => {
        const chat = tree?.chats.find(({ id }) => id === chatId);
        return chat === undefined ? null : chatTitle(chat, names);
      },
      botName: (botId) => names.get(botId) ?? t("screen.theBot"),
    };
  }, [store, views, coding, online, bots, tree, t]);
  return <WorkContext value={access}>{children}</WorkContext>;
}
