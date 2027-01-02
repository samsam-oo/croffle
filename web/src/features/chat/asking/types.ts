/** What a bot asks the user in a chat, as the engine sends it (`/api/asking`). */
import type { SentImage } from "../../connection";
import type { PictureRef } from "./pictures";

export type Presentation =
  "quick_reply" | "choice_card" | "form" | "comparison" | "review" | "wizard";

export type QuestionType =
  | "single_select"
  | "multi_select"
  | "boolean"
  | "text"
  | "textarea"
  | "number"
  | "date"
  | "time"
  | "datetime"
  | "date_range"
  | "slider"
  | "ranking"
  | "image_select"
  | "file"
  | "color"
  | "location"
  | "entity_select"
  | "photo";

export interface DateRange {
  readonly start: string;
  readonly end: string;
}

export interface FileValue {
  readonly name: string;
  readonly content: string;
  /**
   * How many files were chosen at once, which have neither a name nor content
   * here: only one can be sent, so the engine never gets this.
   */
  readonly count?: number;
}

/** A photo for an answer, tellable from the same one added twice. */
export interface Photo extends SentImage {
  readonly id: number;
}

export interface Option {
  readonly id: string;
  readonly label: string;
  readonly description?: string;
  /** Index into the bot's gallery that `image_cursor` names. */
  readonly image?: number;
  /** The message with its picture; older cards name it on the question. */
  readonly image_cursor?: string;
  /** Rows of a comparison, by name. */
  readonly details?: Readonly<Record<string, string>>;
}

export interface Validation {
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly min_length?: number;
  readonly max_length?: number;
  readonly min_selected?: number;
  readonly max_selected?: number;
}

export interface Question {
  readonly id: string;
  readonly type: QuestionType;
  readonly title: string;
  readonly description?: string;
  /** Why the bot asks. */
  readonly reason?: string;
  /** True unless given. */
  readonly required?: boolean;
  /** Pictures of messages of the bot that the question is about. */
  readonly images?: readonly PictureRef[];
  readonly options?: readonly Option[];
  /** The option the bot recommends, by ID. */
  readonly recommended?: string;
  readonly recommendation_reason?: string;
  /** An option ID, option IDs or the plain value, by type. */
  readonly default?: string | number | boolean | readonly string[] | DateRange;
  readonly placeholder?: string;
  readonly allow_other?: boolean;
  readonly allow_delegate?: boolean;
  readonly allow_skip?: boolean;
  readonly validation?: Validation;
  readonly unit?: string;
  /** Shown only while an earlier visible question has this answer. */
  readonly visible_when?: {
    readonly question: string;
    readonly equals: string | boolean | number;
  };
  readonly entity?: "bot" | "node";
  /** Its options refer to the bot's live screen. */
  readonly screen?: boolean;
  /** It is about a step in the bot's default browser, which the card opens. */
  readonly take_control?: boolean;
  /** The message whose images the options index, for `image_select`. */
  readonly image_cursor?: string;
}

export interface Prompt {
  readonly title: string;
  readonly description?: string;
  /** A form unless given. */
  readonly presentation?: Presentation;
  readonly questions: readonly Question[];
  readonly timeout_seconds?: number;
}

export type Answer =
  | { readonly state: "answered"; readonly option: string }
  | { readonly state: "answered"; readonly options: readonly string[] }
  | { readonly state: "answered"; readonly other: string }
  | {
      readonly state: "answered";
      readonly value: string | number | boolean | DateRange | FileValue;
    }
  /** Photos still on this device; `answersToSend` names their uploads. */
  | { readonly state: "answered"; readonly photos: readonly Photo[] }
  /** What the engine gets for those. */
  | { readonly state: "answered"; readonly image_ids: readonly string[] }
  | { readonly state: "delegated" }
  | { readonly state: "skipped" };

export type Answers = Readonly<Record<string, Answer>>;

export interface AskRequest {
  readonly request_id: string;
  readonly session_id: string;
  readonly bot_id: string;
  readonly turn: string;
  /** When the engine closes it, or null when it waits for as long as it takes. */
  readonly expires_at_ms: number | null;
  readonly prompt: Prompt;
}

/**
 * A friend's bot that offers to pass a question on to the friend: a card of
 * the engine, which no bot of the user waits for.
 */
export interface FriendAsk {
  readonly request_id: string;
  /** The chat that shows it. */
  readonly session_id: string;
  /** The chat with the bot, by its room, and the offer in it. */
  readonly room: string;
  readonly offer: string;
  /** The friend's name, and that of the bot. */
  readonly name: string;
  readonly bot: string;
  /** Others in that chat read the answer too. */
  readonly shared: boolean;
  readonly question: string;
  readonly state: "open" | "waiting" | "answered" | "not_asked" | "closed";
}

export type Submission =
  | {
      readonly request_id: string;
      readonly status: "answered";
      readonly answers: Answers;
    }
  | { readonly request_id: string; readonly status: "cancelled" };
