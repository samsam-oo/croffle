/**
 * Replies and answers given right in a notification. Each goes to the one
 * chat, and the one question, the notification names, and only while this
 * device is still paired as it was then. Every failure is a
 * `NotificationProblem`, and nothing is sent again by itself.
 */
import { t, type PlainKey } from "../../i18n";
import {
  CHANNEL_APPROVALS,
  type NotificationTarget,
} from "../../liveNotifications";
import { answerProblem, isBlank } from "../chat/asking/answers";
import type { Answer, Question } from "../chat/asking/types";
import {
  closedProblem,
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

/**
 * Why nothing was sent or loaded, for the user: `text` says it in the language
 * of the app now, also after a change of it. It never tells what the user
 * wrote.
 */
export class NotificationProblem extends Error {
  readonly text: () => string;

  constructor(reason: PlainKey | (() => string)) {
    const text = typeof reason === "string" ? () => t(reason) : reason;
    super(text());
    this.text = text;
  }
}

const NOT_SENT = "notifications.problem.notSent";
const OLD_PAIRING = "notifications.problem.oldPairing";
const NEEDS_CHAT = "notifications.problem.needsChat";

async function checkPairing(
  key: string,
  { binding }: NotificationTarget,
  failure: PlainKey,
): Promise<void> {
  const current = await notificationBinding(key).catch(() => {
    throw new NotificationProblem(failure);
  });
  if (current !== binding) throw new NotificationProblem(OLD_PAIRING);
}

/** The question a notification asks, if it can be answered outside its form. */
async function openQuestion(
  key: string,
  target: NotificationTarget,
  requestId: string,
  failure: PlainKey,
): Promise<Question> {
  const [{ requests }] = await Promise.all([
    getAsking(key).catch(() => {
      throw new NotificationProblem(failure);
    }),
    checkPairing(key, target, failure),
  ]);
  // Another question of the same chat is never the one meant.
  const request = requests.find(
    ({ request_id, session_id }) =>
      request_id === requestId && session_id === target.session_id,
  );
  if (request === undefined) throw new NotificationProblem(closedProblem);
  const [question, ...others] = request.prompt.questions;
  if (
    question === undefined ||
    others.length > 0 ||
    // Its options need the picture of the screen beside them.
    question.screen === true ||
    // As does one about pictures.
    question.images !== undefined ||
    // Its answer follows a step in the bot's browser, which the card opens.
    question.take_control === true
  ) {
    throw new NotificationProblem(NEEDS_CHAT);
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
    throw new NotificationProblem(NEEDS_CHAT);
  }
  return options.map(({ id, label }) => ({ id, label }));
}

function textAnswer(question: Question, text: string): Answer {
  const answer: Answer = { state: "answered", value: text };
  // Also for an optional question: sending nothing is not skipping it.
  if (isBlank(answer)) {
    throw new NotificationProblem("notifications.problem.noAnswer");
  }
  if (question.type === "text" && /[\n\r\u2028\u2029]/u.test(text)) {
    throw new NotificationProblem("notifications.problem.oneLine");
  }
  if (answerProblem(question, answer) !== null) {
    throw new NotificationProblem(() => answerProblem(question, answer) ?? "");
  }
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
  throw new NotificationProblem(NEEDS_CHAT);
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
function replyProblem(text: string): NotificationProblem | null {
  if (text.trim() === "") {
    return new NotificationProblem("notifications.problem.noMessage");
  }
  if (text.includes("\0")) {
    return new NotificationProblem("notifications.problem.nul");
  }
  const bytes = byteLength(text);
  if (bytes > MAX_MESSAGE_BYTES) {
    return new NotificationProblem(() =>
      t("notifications.problem.tooLong", {
        size: String(bytes),
        max: String(MAX_MESSAGE_BYTES),
      }),
    );
  }
  return mayBeCommand(text)
    ? new NotificationProblem("notifications.problem.command")
    : null;
}

/**
 * The options to choose from, in the question's order. Rejects when it was
 * closed, or needs its form to be answered.
 */
export async function loadNotificationChoices(
  key: string,
  target: NotificationTarget,
  requestId: string,
): Promise<readonly NotificationChoice[]> {
  return choicesOf(
    await openQuestion(key, target, requestId, "notifications.problem.choices"),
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
    throw new NotificationProblem("notifications.problem.review");
  }
  if (key === "" || engine.status !== "online") {
    throw new NotificationProblem(NOT_SENT);
  }
  if (response.type === "reply") {
    const { text } = response;
    const problem = replyProblem(text);
    if (problem !== null) throw problem;
    await checkPairing(key, target, NOT_SENT);
    if (!current()) throw new NotificationProblem(OLD_PAIRING);
    if (!engine.send(BigInt(target.session_id), text)) {
      throw new NotificationProblem(NOT_SENT);
    }
    return;
  }
  const { request_id } = response;
  const question = await openQuestion(key, target, request_id, NOT_SENT);
  const answer = answerTo(question, response);
  if (!current()) throw new NotificationProblem(OLD_PAIRING);
  await sendSubmission(key, {
    request_id,
    status: "answered",
    answers: { [question.id]: answer },
  }).catch((error: unknown) => {
    throw new NotificationProblem(() => submitProblem(error));
  });
}
