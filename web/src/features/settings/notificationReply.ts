/**
 * Replies and answers given right in a notification. Each goes to the one
 * chat, and the one question, the notification names, and only while this
 * device is still paired as it was then. Every failure is an `Error` to show
 * as it is, never holding what the user wrote, and nothing is sent again by
 * itself.
 */
import {
  CHANNEL_APPROVALS,
  type NotificationTarget,
} from "../../liveNotifications";
import { answerProblem, isBlank } from "../chat/asking/answers";
import type { Answer, Question } from "../chat/asking/types";
import {
  CLOSED,
  getAsking,
  sendSubmission,
  submitProblem,
} from "../chat/asking/useAsking";
import {
  MAX_MESSAGE_BYTES,
  byteLength,
  parseAction,
  reveal,
} from "../chat/text";
import type { Engine } from "../connection";
import { notificationBinding } from "./api";

export type NotificationResponse =
  | { readonly type: "reply"; readonly text: string }
  | {
      readonly type: "answer";
      readonly request_id: string;
      readonly text: string;
    }
  | {
      readonly type: "answer";
      readonly request_id: string;
      readonly value: boolean;
    }
  /** Only on the web: a choice from `loadNotificationChoices`. */
  | {
      readonly type: "answer";
      readonly request_id: string;
      readonly option: string;
    };

type AnswerResponse = Extract<NotificationResponse, { type: "answer" }>;

export interface NotificationChoice {
  readonly id: string;
  readonly label: string;
}

const NOT_SENT = "Not sent. Check the connection and try again.";
const OLD_PAIRING =
  "This notification is from an earlier connection. Nothing was sent.";
const NEEDS_CHAT = "Open the chat to answer this question.";

async function checkPairing(
  key: string,
  { binding }: NotificationTarget,
  failure: string,
): Promise<void> {
  const current = await notificationBinding(key).catch(() => {
    throw new Error(failure);
  });
  if (current !== binding) throw new Error(OLD_PAIRING);
}

/** The question a notification asks, if it can be answered outside its form. */
async function openQuestion(
  key: string,
  target: NotificationTarget,
  requestId: string,
  failure: string,
): Promise<Question> {
  const [requests] = await Promise.all([
    getAsking(key).catch(() => {
      throw new Error(failure);
    }),
    checkPairing(key, target, failure),
  ]);
  // Another question of the same chat is never the one meant.
  const request = requests.find(
    ({ request_id, session_id }) =>
      request_id === requestId && session_id === target.session_id,
  );
  if (request === undefined) throw new Error(CLOSED);
  const [question, ...others] = request.prompt.questions;
  if (
    question === undefined ||
    others.length > 0 ||
    // Its options need the picture of the screen beside them.
    question.screen === true ||
    // Its answer follows a step in the bot's browser, which the card opens.
    question.take_control === true
  ) {
    throw new Error(NEEDS_CHAT);
  }
  return question;
}

/** The choices of a question whose labels alone say everything about them. */
function choicesOf({
  type,
  options = [],
}: Question): readonly NotificationChoice[] {
  if (
    type !== "single_select" ||
    options.length === 0 ||
    options.some(
      ({ label, description, image, details }) =>
        description !== undefined ||
        image !== undefined ||
        details !== undefined ||
        reveal(label).some(({ hidden }) => hidden),
    )
  ) {
    throw new Error(NEEDS_CHAT);
  }
  return options.map(({ id, label }) => ({ id, label }));
}

function textAnswer(question: Question, text: string): Answer {
  const answer: Answer = { state: "answered", value: text };
  // Also for an optional question: sending nothing is not skipping it.
  const problem = isBlank(answer)
    ? "Write an answer."
    : question.type === "text" && /[\n\r\u2028\u2029]/u.test(text)
      ? "Write your answer on one line."
      : answerProblem(question, answer);
  if (problem !== null) throw new Error(problem);
  return answer;
}

/** The response as an answer to `question`; one of another kind is refused. */
function answerTo(question: Question, response: AnswerResponse): Answer {
  if ("text" in response) {
    if (question.type === "text" || question.type === "textarea") {
      return textAnswer(question, response.text);
    }
  } else if ("value" in response) {
    if (question.type === "boolean") {
      return { state: "answered", value: response.value };
    }
  } else if (choicesOf(question).some(({ id }) => id === response.option)) {
    return { state: "answered", option: response.option };
  }
  throw new Error(NEEDS_CHAT);
}

/**
 * Whether the engine may read `text` as a node command, also after mentions.
 * Which mentions are real is not known here: a participant's name can hold
 * spaces, so a command after any leading `@` counts.
 */
function mayBeCommand(text: string): boolean {
  if (parseAction(text) !== null) return true;
  return (
    text.trimStart().startsWith("@") &&
    Array.from(text.matchAll(/\s(?=\/)/gu)).some(
      ({ index }) => parseAction(text.slice(index)) !== null,
    )
  );
}

/** What keeps a reply from being sent, or null. */
function replyProblem(text: string): string | null {
  if (text.trim() === "") return "Write a message.";
  if (text.includes("\0")) {
    return "Remove the NUL character (U+0000) to send.";
  }
  const bytes = byteLength(text);
  if (bytes > MAX_MESSAGE_BYTES) {
    return `Too long: ${String(bytes)} of ${String(MAX_MESSAGE_BYTES)} bytes.`;
  }
  return mayBeCommand(text) ? "Open the chat to send a command." : null;
}

/**
 * The options to choose from, in the question's order. Rejects with an error
 * to show when it was closed, or needs its form to be answered.
 */
export async function loadNotificationChoices(
  key: string,
  target: NotificationTarget,
  requestId: string,
): Promise<readonly NotificationChoice[]> {
  return choicesOf(
    await openQuestion(
      key,
      target,
      requestId,
      "Could not load the choices. Try again.",
    ),
  );
}

/**
 * Sends a reply to the chat, or an answer to the exact question. An answer
 * is never sent as a message, whatever became of its question. `current`
 * tells whether `engine` is still the pairing in use, right before sending.
 */
export async function sendNotificationResponse(
  engine: Pick<Engine, "key" | "send" | "status">,
  target: NotificationTarget,
  response: NotificationResponse,
  current: () => boolean,
): Promise<void> {
  const { key } = engine;
  if (
    target.session_id === CHANNEL_APPROVALS ||
    target.session_id === "inbox"
  ) {
    throw new Error("Open croffle to review this request.");
  }
  if (key === "" || engine.status !== "online") throw new Error(NOT_SENT);
  if (response.type === "reply") {
    const { text } = response;
    const problem = replyProblem(text);
    if (problem !== null) throw new Error(problem);
    await checkPairing(key, target, NOT_SENT);
    if (!current()) throw new Error(OLD_PAIRING);
    if (!engine.send(BigInt(target.session_id), text)) {
      throw new Error(NOT_SENT);
    }
    return;
  }
  const { request_id } = response;
  const question = await openQuestion(key, target, request_id, NOT_SENT);
  const answer = answerTo(question, response);
  if (!current()) throw new Error(OLD_PAIRING);
  await sendSubmission(key, {
    request_id,
    status: "answered",
    answers: { [question.id]: answer },
  }).catch((error: unknown) => {
    throw new Error(submitProblem(error));
  });
}
