/**
 * Design preview only: other questions for the chat "Rewrite the onboarding
 * email", by the address. `?ask=pictures` has pictures below the question,
 * `?ask=options` beside the options, `?ask=both` both, of one card that also
 * picks several, `?ask=missing` ones that never load, and `?ask=photo` asks
 * for photos; `?ask=refused` is the same, but the second upload fails once.
 */
import type {
  Answers,
  Option,
  Prompt,
  Question,
} from "../features/chat/asking/types";
import { uploads } from "./media";

/** Read before the app replaces the address, which keeps no query. */
const SHOWN = new URLSearchParams(window.location.search).get("ask");

/** Names no event of the log; what it has is drawn here. */
const DRAWN = "900000000000001";
const LOST = "900000000000002";
const STYLES = ["Grid", "Spreadsheet", "Title row", "Bare rows"] as const;

const picture = (image: number) => ({
  image,
  image_cursor: SHOWN === "missing" ? LOST : DRAWN,
});

const styles = (pictured: boolean): readonly Option[] =>
  STYLES.map((label, index) => ({
    id: String(index),
    label,
    ...(pictured ? picture(index) : {}),
  }));

const TABLE: Question = {
  id: "table",
  type: "single_select",
  title: "31. Table design",
  description: "Look at the lines and the space around them.",
  recommended: "0",
};

const PROMPTS: Readonly<Record<string, Prompt>> = {
  pictures: {
    title: "Settle the drafts",
    questions: [{ ...TABLE, images: [picture(0)], options: styles(false) }],
  },
  options: {
    title: "Settle the drafts",
    questions: [{ ...TABLE, options: styles(true) }],
  },
  both: {
    title: "Settle the drafts",
    questions: [
      { ...TABLE, images: [picture(0)], options: styles(true) },
      {
        id: "steps",
        type: "multi_select",
        title: "33. Showing a command",
        description: "Swipe to compare the three drafts.",
        images: [picture(4), picture(1), picture(2)],
        options: styles(true).slice(0, 3),
      },
    ],
  },
  missing: {
    title: "Settle the drafts",
    questions: [{ ...TABLE, images: [picture(0)], options: styles(true) }],
  },
  photo: {
    title: "Let’s see why the internet drops",
    questions: [
      {
        id: "router",
        type: "photo",
        title: "Take a photo that shows the lights of the router",
      },
    ],
  },
};

export function askedPrompt(): Prompt | undefined {
  return PROMPTS[SHOWN === "refused" ? "photo" : (SHOWN ?? "")];
}

/** The uploads that `answers` name. */
export function photoIds(answers: Answers | undefined): readonly string[] {
  return Object.values(answers ?? {}).flatMap((answer) =>
    answer.state === "answered" && "image_ids" in answer
      ? answer.image_ids
      : [],
  );
}

/** What the engine writes of these cards; undefined for the usual one. */
export function askSummary(
  { questions }: Prompt,
  answers: Answers | undefined,
): string | undefined {
  if (askedPrompt() === undefined || answers === undefined) return undefined;
  return questions
    .map(({ id, title, options = [] }) => {
      const answer = answers[id];
      const picked =
        answer?.state !== "answered"
          ? []
          : "option" in answer
            ? [answer.option]
            : "options" in answer
              ? answer.options
              : [];
      const photos = answer === undefined ? 0 : photoIds({ id: answer }).length;
      const said =
        photos > 0
          ? `${String(photos)} photo${photos === 1 ? "" : "s"}`
          : options
              .filter((option) => picked.includes(option.id))
              .map(({ label }) => label)
              .join(", ");
      return `${title}: ${said === "" ? "Skipped" : said}`;
    })
    .join("\n");
}

type Rgb = readonly [red: number, green: number, blue: number];

/** What the made-up screenshots are drawn in, whatever the theme. */
const PAPER: Rgb = [255, 255, 255];
const DOT: Rgb = [113, 113, 122];
const SHADE: Rgb = [228, 228, 231];
const LINE: Rgb = [212, 212, 216];

/** A made-up screenshot: a table in one of the styles, or a list of steps. */
function draw(style: number): Promise<Blob> {
  const [width, height] = style === 4 ? [760, 800] : [960, 720];
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d");
  if (context === null) throw new Error("No canvas");
  const box = (
    color: Rgb,
    ...[x, y, wide, high]: [number, number, number, number]
  ) => {
    const pixels = new ImageData(wide, high);
    for (let at = 0; at < pixels.data.length; at += 4) {
      pixels.data.set([...color, 255], at);
    }
    context.putImageData(pixels, x, y);
  };
  box(PAPER, 0, 0, width, height);
  context.font = "30px sans-serif";
  const say = (text: string, x: number, y: number) => {
    context.fillText(text, x, y);
  };
  if (style === 4) {
    say("4 tools used · 1 min 2 s", 60, 90);
    ["Searched the web", "Read a file", "Ran the tests", "Built it"].forEach(
      (step, index) => {
        box(DOT, 66, 168 + index * 110, 10, 10);
        say(step, 110, 184 + index * 110);
      },
    );
    return canvas.convertToBlob({ type: "image/png" });
  }
  say("Here is what the check found.", 60, 90);
  const rows = [
    ["Service", "State", "Reply"],
    ["Web", "Fine", "1.2 s"],
    ["Engine", "Fine", "0.8 s"],
    ["Node", "Look", "4.1 s"],
    ["Storage", "Fine", "0.3 s"],
  ];
  rows.forEach((row, index) => {
    const y = 140 + index * 96;
    if (style === 2 ? index === 0 : style === 3 && index % 2 === 0) {
      box(SHADE, 60, y, 840, 96);
    }
    if (style < 2) box(LINE, 60, y, 840, 2);
    row.forEach((cell, column) => {
      if (style < 2) box(LINE, 60 + column * 280, y, 2, 96);
      say(cell, 84 + column * 280, y + 60);
    });
    if (style === 1) say(String(index + 1), 24, y + 60);
  });
  return canvas.convertToBlob({ type: "image/png" });
}

/** The picture at `cursor`, when it is one of a card here. */
export function drawing(
  cursor: string,
  index: number,
): Promise<Response> | undefined {
  if (cursor === LOST) {
    return Promise.resolve(
      Response.json({ error: "not_found" }, { status: 404 }),
    );
  }
  return cursor === DRAWN
    ? draw(index).then(
        (image) =>
          new Response(image, { headers: { "Content-Type": "image/png" } }),
      )
    : undefined;
}

let uploaded = 0;

/** Takes a photo after a moment, as over a phone's connection. */
export async function uploadSlowly(photo: Blob): Promise<Response> {
  uploaded += 1;
  const refused = SHOWN === "refused" && uploaded === 2;
  await new Promise((resolve) => {
    window.setTimeout(resolve, 900);
  });
  return refused
    ? Response.json({ error: "unavailable" }, { status: 503 })
    : Response.json({ id: await uploads.uploadImage(photo) });
}
