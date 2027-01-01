import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

import { t } from "../../i18n";
import { useChatModels } from "../ai/ChatAiModel";
import { attachmentsOf } from "../chat/attachments";
import { ChatLinksContext, useChatLinksOf } from "../chat/chatLinks";
import { sameRecipients } from "../chat/recipients";
import { NEW_SESSION, useNewChat } from "../chat/useNewChat";
import type { Engine } from "../connection";
import { QuickComposer } from "./QuickComposer";
import { QuickFrame } from "./QuickFrame";
import { QuickTranscript } from "./QuickTranscript";

/** A chat that a message refers to, in the window that has the others. */
const openInApp = (id: string) => {
  void invoke("quick_chat_window", {
    action: "open",
    chatId: Number(id),
  }).catch(() => undefined);
};

/** A quick conversation owns its draft and session, never the main route. */
export function QuickChat({ engine }: { readonly engine: Engine }) {
  const [identity, setIdentity] = useState({ key: engine.key, generation: 0 });
  if (identity.key !== engine.key) {
    setIdentity({ key: engine.key, generation: identity.generation + 1 });
  }
  return <Conversation key={identity.generation} engine={engine} />;
}

function Conversation({ engine }: { readonly engine: Engine }) {
  const [drafts] = useState(() => new Map<bigint, string>());
  const [selected, setSelected] = useState<readonly number[] | null>(() =>
    engine.bots[0] ? [engine.bots[0].id] : null,
  );
  if (selected === null && engine.bots[0]) {
    setSelected([engine.bots[0].id]);
  }
  const [chatId, setChatId] = useState<number | null>(null);
  const [opening, setOpening] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const models = useChatModels(engine.key, null);
  const draft = useNewChat({
    engine,
    drafts,
    models,
    onCreated: (id) => {
      setChatId(id);
    },
  });
  const to = selected ?? (engine.bots[0] ? [engine.bots[0].id] : []);
  const lead = engine.bots.find((entry) => entry.id === to[0]);
  const bot =
    lead === undefined
      ? null
      : { ...lead, sessionId: chatId === null ? NEW_SESSION : BigInt(chatId) };
  const room = engine.tree?.chats.find((entry) => entry.id === chatId);
  const title = room?.title ?? t("app.quickChat.title");
  const busy = draft.sending || opening;

  function choose(next: readonly number[]) {
    if (busy || sameRecipients(next, to)) return;
    // Existing conversations never change their membership. A picker change
    // starts a fresh session; a draft keeps the words being addressed.
    if (chatId !== null) {
      drafts.delete(NEW_SESSION);
      attachmentsOf(drafts).clear(NEW_SESSION);
    }
    setSelected(next);
    setChatId(null);
    setProblem(null);
    draft.choose(next);
  }

  function open() {
    if (busy) return;
    const sessionId = chatId === null ? NEW_SESSION : BigInt(chatId);
    const attached = attachmentsOf(drafts).get(sessionId);
    const keepDraft =
      Boolean(drafts.get(sessionId)) ||
      attached.reading + attached.images.length + attached.files.length > 0;
    setOpening(true);
    setProblem(null);
    void invoke("quick_chat_window", {
      action: "open",
      ...(chatId === null ? { botIds: to } : { chatId }),
      ...(keepDraft ? { keepDraft: true } : {}),
    }).then(
      () => {
        setOpening(false);
      },
      () => {
        setOpening(false);
        setProblem(t("app.quickChat.openFailed"));
      },
    );
  }

  const history =
    bot !== null && (chatId !== null || draft.message !== null) ? (
      <QuickTranscript
        engine={engine}
        bot={bot}
        to={to}
        first={draft.message}
      />
    ) : null;
  const composer = (
    <>
      {problem !== null ? (
        <p role="alert" className="px-4 text-sm text-destructive">
          {problem}
        </p>
      ) : null}
      {bot === null ? (
        <p role="status" className="px-4 py-3 text-sm text-muted-foreground">
          {t("app.quickChat.noBots")}
        </p>
      ) : (
        <QuickComposer
          key={`${String(bot.sessionId)}:${to.join(",")}`}
          engine={engine}
          bot={bot}
          to={to}
          drafts={drafts}
          draft={draft}
        />
      )}
    </>
  );
  const links = useChatLinksOf(engine, openInApp);
  return (
    <ChatLinksContext value={links}>
      <QuickFrame
        engine={engine}
        to={to}
        title={title}
        chatId={chatId}
        busy={busy}
        onChoose={choose}
        history={history}
        onOpen={open}
      >
        {composer}
      </QuickFrame>
    </ChatLinksContext>
  );
}
