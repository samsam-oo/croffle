import { locale } from "../i18n";
import type { FriendAsk } from "../features/chat/asking/types";
import type { RoomDraft, RoomsDemo } from "./rooms";

/**
 * Design preview only: questions to a friend's bot that offers to pass them
 * on. The one asked in a chat with one's own bot has its card there, and a
 * yes is answered after a few seconds; the other is about a question in the
 * room itself.
 */

const LOADED = Date.now();
const MINUTE = 60_000;

/** The chat with one's own bot that asks. */
export const ASKING_CHAT = 203;
const JUNIPER = 1;

const FAR_CARD = "1f".repeat(16);
const NEAR_CARD = "2f".repeat(16);
export const FAR_OFFER = "3f".repeat(16);
export const NEAR_OFFER = "4f".repeat(16);

const WORDS = {
  en: {
    title: "Dinner on Saturday",
    ask: "Ask Rowan’s bot whether they can join us on Saturday.",
    asked: "I asked Fern. I’ll tell you here when there is an answer.",
    question: "Can Rowan join Alex and Noor for dinner on Saturday at 19:00?",
    near: "Does Rowan have a table for eight people we can borrow?",
    offer: "I don’t know. I can ask Rowan if you like.",
    decision: "Yes, gladly! I’ll bring dessert.",
    reply: "Rowan is in and brings dessert. That makes three of you.",
  },
  ko: {
    title: "토요일 저녁",
    ask: "로완 봇한테 토요일에 같이 저녁 먹을 수 있는지 물어봐 줘.",
    asked: "펀에게 물어봤어요. 답이 오면 여기로 알려 드릴게요.",
    question: "토요일 저녁 7시에 알렉스, 누어와 함께 저녁 먹을 수 있나요?",
    near: "여덟 명이 앉을 식탁을 빌릴 수 있을까요?",
    offer: "저는 잘 몰라요. 원하면 Rowan에게 물어볼게요.",
    decision: "좋아요! 디저트는 제가 가져갈게요.",
    reply: "Rowan도 오고 디저트를 가져온대요. 이제 셋이에요.",
  },
} as const;
export const words = WORDS[locale()];

const states = new Map<string, FriendAsk["state"]>([
  [FAR_CARD, "open"],
  [NEAR_CARD, "open"],
]);

/** The chat where the question was asked, up to the card. */
export function askingLog(room: string): readonly RoomDraft[] {
  const said = (kind: string, text: string, ago: number, botId = JUNIPER) => ({
    kind,
    text,
    sessionId: BigInt(ASKING_CHAT),
    botId: BigInt(botId),
    createdAtMs: BigInt(LOADED - ago * MINUTE),
    post: undefined,
  });
  return [
    said("user", words.ask, 7),
    said("ai_started", "", 7),
    said(
      "friend_question",
      JSON.stringify({ room, name: "Rowan", bot: "Fern", shared: false }),
      6,
    ),
    said("assistant", words.asked, 6),
    said("ask_requested", FAR_CARD, 5, 0),
  ];
}

/** The cards, as the engine lists them beside the open questions. */
export function friendAsks(
  room: string,
  roomChat: number,
): readonly FriendAsk[] {
  const card = { room, name: "Rowan", bot: "Fern" };
  return [
    {
      ...card,
      request_id: FAR_CARD,
      session_id: String(ASKING_CHAT),
      offer: FAR_OFFER,
      shared: false,
      question: words.question,
      state: states.get(FAR_CARD) ?? "closed",
    },
    {
      ...card,
      request_id: NEAR_CARD,
      session_id: String(roomChat),
      offer: NEAR_OFFER,
      shared: true,
      question: words.near,
      state: states.get(NEAR_CARD) ?? "closed",
    },
  ];
}

/** Takes a yes or a no to one of them; false for any other question. */
export function answerFriendAsk(
  demo: RoomsDemo,
  roomChat: number,
  body: string,
): boolean {
  const { request_id: id, answers } = JSON.parse(body) as {
    request_id: string;
    answers?: { yes?: { value?: boolean } };
  };
  if (states.get(id) !== "open") return false;
  const yes = answers?.yes?.value === true;
  const chat = id === FAR_CARD ? ASKING_CHAT : roomChat;
  const said = (kind: string, text: string, botId = 0): RoomDraft => ({
    kind,
    text,
    sessionId: BigInt(chat),
    botId: BigInt(botId),
    createdAtMs: BigInt(Date.now()),
    post: undefined,
  });
  states.set(id, yes ? "waiting" : "not_asked");
  const closed = JSON.stringify({
    request_id: id,
    status: "answered",
    title: "",
    summary: "",
  });
  demo.add([said("ask_resolved", closed)]);
  if (yes && id === FAR_CARD)
    window.setTimeout(() => {
      states.set(id, "answered");
      demo.add([
        said("ask_resolved", closed),
        said(
          "friend_result",
          `Answer from Rowan:\n\n> ${words.decision}`,
          JUNIPER,
        ),
        said("ai_started", "", JUNIPER),
        said("assistant", words.reply, JUNIPER),
      ]);
    }, 4000);
  return true;
}
