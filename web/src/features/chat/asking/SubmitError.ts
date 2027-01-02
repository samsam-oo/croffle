import { t, type PlainKey } from "../../../i18n";

/**
 * Why an answer was not sent. A card keeps the error and shows its message,
 * which is always in the language the app has by then.
 */
export class SubmitError extends Error {
  readonly problem: PlainKey;

  constructor(problem: PlainKey, options?: ErrorOptions) {
    super(undefined, options);
    this.problem = problem;
  }

  /** The photos were uploaded too long ago, or are used already. */
  get photosGone(): boolean {
    return this.problem === "chatAsking.send.photosGone";
  }

  override get message(): string {
    return t(this.problem);
  }
}
