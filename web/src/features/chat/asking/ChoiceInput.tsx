import { ImageOff, LoaderCircle, Maximize2, Monitor } from "lucide-react";
import {
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { t, useT } from "../../../i18n";
import {
  Badge,
  Button,
  Choice,
  cn,
  Input,
  type ChoiceProps,
} from "../../../ui";
import { BotAvatar } from "../../bots/BotAvatar";
import { PlainText } from "../PlainText";
import { Thumbnail } from "../Thumbnail";
import { ScreenPicture } from "./Picture";
import type { Option, Presentation, Question } from "./types";
import { useOptionPictures, type OptionPictures } from "./useOptionPictures";
import { picksOf, valueOf, type WidgetProps } from "./widget";

/** More options than this get a search field. */
const MANY = 10;
/** Most options that fit side by side in a table. */
const MAX_COLUMNS = 3;

/** From `sm` up, where a comparison has room for columns. */
const WIDE = "(min-width: 40rem)";

function onWide(listener: () => void): () => void {
  if (!("matchMedia" in window)) return () => undefined;
  const list = window.matchMedia(WIDE);
  list.addEventListener("change", listener);
  return () => {
    list.removeEventListener("change", listener);
  };
}

const isWide = () => "matchMedia" in window && window.matchMedia(WIDE).matches;

/** The names of all compared rows; an option may lack some. */
function detailNames(options: readonly Option[]): readonly string[] {
  return [
    ...new Set(options.flatMap(({ details }) => Object.keys(details ?? {}))),
  ];
}

function DetailValue({
  option,
  name,
}: {
  readonly option: Option;
  readonly name: string;
}) {
  const t = useT();
  const { details = {} } = option;
  // A name such as "constructor" must not find what every object has.
  const value = Object.hasOwn(details, name) ? details[name] : undefined;
  return value === undefined ? (
    <>
      <span aria-hidden="true">–</span>
      <span className="sr-only">{t("chatAsking.choice.notGiven")}</span>
    </>
  ) : (
    <PlainText text={value} />
  );
}

function DetailList({
  option,
  names,
  stacked,
}: {
  readonly option: Option;
  readonly names: readonly string[];
  /** Each name above its value, for long ones. */
  readonly stacked: boolean;
}) {
  return (
    <dl className="flex min-w-0 flex-col gap-1">
      {names.map((name) => (
        <div
          key={name}
          className={cn(
            "flex min-w-0",
            stacked ? "flex-col gap-0.5" : "items-baseline gap-3",
          )}
        >
          <dt className={cn(!stacked && "w-20 shrink-0")}>
            <PlainText text={name} />
          </dt>
          <dd className="min-w-0 flex-1 whitespace-pre-wrap text-foreground">
            <DetailValue option={option} name={name} />
          </dd>
        </div>
      ))}
    </dl>
  );
}

type RenderChoice = (
  option: Option,
  extra?: Partial<
    Pick<
      ChoiceProps,
      | "aria-describedby"
      | "className"
      | "cover"
      | "detail"
      | "media"
      | "overlay"
    >
  >,
) => ReactNode;

/** Options side by side, with one row for each thing compared. */
function ComparisonTable({
  options,
  names,
  choice,
}: {
  readonly options: readonly Option[];
  readonly names: readonly string[];
  readonly choice: RenderChoice;
}) {
  const id = useId();
  const rowId = (row: number) => `${id}-${String(row)}`;
  const cellId = (row: number, column: number) =>
    `${rowId(row)}-${String(column)}`;
  return (
    <table className="w-full table-fixed border-separate text-left text-sm">
      <thead>
        <tr>
          <td />
          {options.map((option, column) => (
            <th key={option.id} scope="col" className="align-top font-normal">
              {choice(option, {
                // Its column, each value after the name of its row.
                "aria-describedby": names
                  .map((_, row) => `${rowId(row)} ${cellId(row, column)}`)
                  .join(" "),
              })}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {names.map((name, row) => (
          <tr key={name}>
            <th
              id={rowId(row)}
              scope="row"
              className="
                px-1 py-2 align-top font-normal wrap-anywhere
                text-muted-foreground
              "
            >
              <PlainText text={name} />
            </th>
            {options.map((option, column) => (
              <td
                key={option.id}
                id={cellId(row, column)}
                className="
                  px-3 py-2 align-top wrap-anywhere whitespace-pre-wrap
                  text-foreground
                "
              >
                <DetailValue option={option} name={name} />
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Options as tiles under their pictures. */
function ImageChoices({
  options,
  pictures,
  choice,
}: {
  readonly options: readonly Option[];
  readonly pictures: OptionPictures;
  readonly choice: RenderChoice;
}) {
  const t = useT();
  return (
    <div
      className="
        grid grid-cols-2 gap-2
        sm:grid-cols-3
      "
    >
      {options.map((option) => {
        const shown = pictures.imageOf(option);
        const loaded = shown !== "none" && shown !== null;
        const missing = (
          <span
            className="
              flex aspect-square w-full items-center justify-center rounded-t-lg
              bg-surface-sunken text-muted-foreground
            "
          >
            {loaded ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-5 sign-in-spinner"
              />
            ) : (
              <ImageOff aria-hidden="true" className="size-5" />
            )}
          </span>
        );
        return choice(option, {
          className: "justify-start",
          cover:
            loaded && shown !== undefined ? (
              <Thumbnail
                decorative
                image={shown}
                className="
                  aspect-square w-full rounded-t-lg bg-surface-sunken
                  object-contain
                "
              >
                {missing}
              </Thumbnail>
            ) : (
              missing
            ),
          overlay:
            shown === "none" || shown === undefined ? null : shown === null ? (
              <Button
                variant="secondary"
                size="sm"
                aria-label={t("chatAsking.picture.retryOf", {
                  option: option.label,
                })}
                className="absolute top-2 right-2"
                onClick={() => {
                  pictures.press(option);
                }}
              >
                {t("chatAsking.retry")}
              </Button>
            ) : (
              <Button
                variant="secondary"
                size="icon"
                data-picture-of={option.id}
                aria-haspopup="dialog"
                aria-label={t("chatAsking.picture.openOf", {
                  option: option.label,
                })}
                title={t("chatAsking.picture.open")}
                className="absolute top-2 right-2"
                onClick={() => {
                  pictures.press(option);
                }}
              >
                <Maximize2 aria-hidden="true" className="size-4" />
              </Button>
            ),
        });
      })}
    </div>
  );
}

/** How many to pick, when that is less obvious than any number. */
function pickHint({ type, options, validation }: Question): string | null {
  if (type !== "multi_select" || options === undefined) return null;
  const min = validation?.min_selected ?? 0;
  const max = validation?.max_selected ?? options.length;
  if (max >= options.length) {
    return min > 1
      ? t("chatAsking.choice.atLeast", { min: String(min) })
      : null;
  }
  if (min === max) {
    return t("chatAsking.choice.exactly", { number: String(max) });
  }
  return min > 1
    ? t("chatAsking.choice.between", { min: String(min), max: String(max) })
    : t("chatAsking.choice.upTo", { max: String(max) });
}

function matches({ label, description = "" }: Option, query: string): boolean {
  return `${label}\n${description}`
    .toLocaleLowerCase()
    .includes(query.trim().toLocaleLowerCase());
}

/**
 * Every question answered by picking: one or several options, yes or no, a
 * picture, a bot or node, or something on the bot's screen. Several options
 * keep the order they are offered in.
 */
export function ChoiceInput({
  question,
  answer,
  onChange,
  deviceKey,
  screenshot,
  presentation,
}: WidgetProps & {
  readonly deviceKey: string;
  readonly screenshot?: string | undefined;
  readonly presentation: Presentation;
}) {
  const t = useT();
  const group = useId();
  const hintId = useId();
  const [query, setQuery] = useState("");
  const wide = useSyncExternalStore(onWide, isWide);
  const { type, title } = question;
  const several = type === "multi_select";
  const yesNo = type === "boolean";
  const options: readonly Option[] = yesNo
    ? [
        { id: "true", label: t("chatAsking.choice.yes") },
        { id: "false", label: t("chatAsking.choice.no") },
      ]
    : (question.options ?? []);
  const value = valueOf(answer);
  const picked = yesNo
    ? typeof value === "boolean"
      ? [String(value)]
      : []
    : picksOf(answer);
  const comparing = presentation === "comparison";
  const names = comparing ? detailNames(options) : [];
  const many = options.length > MANY;
  // What is picked stays in view, whatever is searched for.
  const shown = many
    ? options.filter(
        (option) => picked.includes(option.id) || matches(option, query),
      )
    : options;
  const hint = pickHint(question);

  const pick = (id: string, on: boolean) => {
    if (several) {
      const next = options
        .map((option) => option.id)
        .filter((each) => (each === id ? on : picked.includes(each)));
      onChange(
        next.length === 0 ? undefined : { state: "answered", options: next },
      );
    } else if (yesNo) {
      onChange({ state: "answered", value: id === "true" });
    } else {
      onChange({ state: "answered", option: id });
    }
  };

  const area = useRef<HTMLDivElement>(null);
  const pictures = useOptionPictures(
    question,
    options,
    deviceKey,
    area,
    (id) => {
      pick(id, true);
    },
  );
  const describe = (
    option: Option,
    rows: readonly string[],
  ): ReactNode | undefined =>
    option.description === undefined && rows.length === 0 ? undefined : (
      <>
        {option.description === undefined ? null : (
          <p className="whitespace-pre-wrap">
            <PlainText text={option.description} />
          </p>
        )}
        {rows.length === 0 ? null : (
          <DetailList
            option={option}
            names={rows}
            stacked={presentation === "review"}
          />
        )}
      </>
    );

  const choice: RenderChoice = (option, extra) => (
    <Choice
      key={option.id}
      {...(pictures.imageOf(option) === "none"
        ? {}
        : {
            overlay: pictures.small(option),
            className: "min-h-18 pr-16 pointer-coarse:min-h-18",
          })}
      type={several ? "checkbox" : "radio"}
      name={group}
      value={option.id}
      checked={picked.includes(option.id)}
      onCheckedChange={(on) => {
        pick(option.id, on);
      }}
      label={<PlainText text={option.label} />}
      badge={
        question.recommended === option.id ? (
          <Badge variant="secondary">
            {t("chatAsking.choice.recommended")}
          </Badge>
        ) : undefined
      }
      detail={describe(
        option,
        comparing ? names : Object.keys(option.details ?? {}),
      )}
      {...extra}
    />
  );

  let list: ReactNode;
  if (type === "image_select") {
    list = (
      <ImageChoices options={options} pictures={pictures} choice={choice} />
    );
  } else if (
    comparing &&
    wide &&
    names.length > 0 &&
    options.length <= MAX_COLUMNS
  ) {
    list = (
      <ComparisonTable
        options={options}
        names={names}
        // The rows of the table have the details.
        choice={(option, extra) =>
          choice(option, { detail: describe(option, []), ...extra })
        }
      />
    );
  } else {
    list = (
      <div
        className={cn(
          "grid gap-2",
          yesNo && "grid-cols-2",
          comparing && "sm:grid-cols-2",
          many && "asking-options overflow-y-auto overscroll-contain p-1",
        )}
      >
        {shown.map((option) =>
          choice(option, {
            media:
              // Only entity_select gets its options from the engine's own roster.
              type === "entity_select" && question.entity === "bot" ? (
                <BotAvatar
                  name={option.label}
                  botId={Number(option.id)}
                  size="sm"
                />
              ) : question.entity === "node" ? (
                <Monitor
                  aria-hidden="true"
                  className="size-5 shrink-0 text-muted-foreground"
                />
              ) : undefined,
          }),
        )}
      </div>
    );
  }

  const choices = (
    <div
      ref={area}
      // Several choices belong to the group around the question itself.
      {...(several
        ? {}
        : {
            role: "radiogroup",
            "aria-label": title,
            "aria-required": question.required !== false,
          })}
      className="flex min-w-0 flex-col gap-2"
    >
      {hint === null ? null : (
        <p id={hintId} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
      {many && type !== "image_select" ? (
        <>
          <Input
            type="search"
            aria-label={t("chatAsking.choice.search")}
            placeholder={t("chatAsking.choice.search")}
            autoComplete="off"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
            }}
            onKeyDown={(event) => {
              // Enter ends a search; it never sends the answers.
              if (event.key === "Enter") event.preventDefault();
            }}
          />
          <p role="status" className="text-xs text-muted-foreground">
            {query.trim() === ""
              ? null
              : options.some((option) => matches(option, query))
                ? null
                : t("chatAsking.choice.noMatch")}
          </p>
        </>
      ) : null}
      {list}
      {pictures.viewer}
    </div>
  );

  return question.screen === true ? (
    <div
      className="
        grid min-w-0 gap-3
        sm:grid-cols-2
      "
    >
      <ScreenPicture screenshot={screenshot} />
      {choices}
    </div>
  ) : (
    choices
  );
}
