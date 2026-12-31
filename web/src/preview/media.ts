/** The images and files in the preview's chats, which stay in its memory. */
import type {
  Attachments,
  ChatEvent,
  Engine,
  SentFile,
} from "../features/connection";

/** Every image and file by its ID. */
const images = new Map<string, () => Promise<Blob>>();
const files = new Map<string, Omit<SentFile, "data">>();
/** What a message to a bot came with, by its cursor. */
const attached = new Map<bigint, Pick<Attachments, "imageIds" | "fileIds">>();

let made = 0;
function newId(): string {
  made += 1;
  return made.toString(16).padStart(32, "f0");
}

type Rgb = readonly [red: number, green: number, blue: number];

const mix = (from: Rgb, to: Rgb, part: number): Rgb => [
  from[0] + (to[0] - from[0]) * part,
  from[1] + (to[1] - from[1]) * part,
  from[2] + (to[2] - from[2]) * part,
];

/** A lake at sunrise at (x, y), from (0, 0) to (1, 1). */
function lakeAt(x: number, y: number): Rgb {
  if (y > 0.62) return mix([224, 159, 107], [51, 80, 110], (y - 0.62) / 0.38);
  const ridge = Math.min(
    0.28 + 1.1 * Math.abs(x - 0.22),
    0.4 + 0.9 * Math.abs(x - 0.5),
  );
  if (y > ridge) return [41, 50, 65];
  if (Math.hypot((x - 0.76) * 1.5, y - 0.46) < 0.08) return [255, 232, 194];
  return mix([61, 90, 128], [244, 162, 97], y / 0.62);
}

/** Drawn here, as the preview loads no picture. */
function lake(): Promise<Blob> {
  const [width, height] = [720, 480];
  const picture = new ImageData(width, height);
  for (let at = 0; at < width * height; at += 1) {
    const color = lakeAt((at % width) / width, Math.floor(at / width) / height);
    picture.data.set([...color, 255], at * 4);
  }
  const canvas = new OffscreenCanvas(width, height);
  canvas.getContext("2d")?.putImageData(picture, 0, 0);
  return canvas.convertToBlob({ type: "image/png" });
}

export const LAKE = "5e".repeat(16);
images.set(LAKE, lake);
export const PLAN = "5f".repeat(16);
files.set(PLAN, { name: "Launch plan.pdf", type: "pdf" });

export const uploads: Required<Pick<Engine, "uploadImage" | "uploadFile">> = {
  uploadImage: (image) => {
    const id = newId();
    images.set(id, () => Promise.resolve(image));
    return Promise.resolve(id);
  },
  uploadFile: ({ name, type }) => {
    const id = newId();
    files.set(id, { name, type });
    return Promise.resolve(id);
  },
};

/** The message at `cursor` came with `sent`. */
export function keep(cursor: bigint, sent: Attachments): void {
  attached.set(cursor, sent);
}

/** The uploads as a post names them. */
export function named(imageIds: readonly string[], fileIds: readonly string[]) {
  return [
    ...imageIds.map((id) => ({
      id,
      type: "image/png",
      size: 200_000,
      image: true,
    })),
    ...fileIds.map((id) => ({
      id,
      name: files.get(id)?.name ?? "",
      type: files.get(id)?.type ?? "text",
      size: 48_200,
    })),
  ];
}

const idsOf = (event: ChatEvent, image: boolean): readonly string[] =>
  event.post === undefined
    ? (attached.get(event.cursor)?.[image ? "imageIds" : "fileIds"] ?? [])
    : event.post.files
        .filter((file) => file.image === image)
        .map(({ id }) => id);

/** Image `index` of `event`; one the preview lacks is still on its way. */
export async function imageOf(
  event: ChatEvent,
  index: number,
): Promise<Response> {
  const image = images.get(idsOf(event, true)[index] ?? "");
  return image === undefined
    ? Response.json({ error: "conflict" }, { status: 409 })
    : new Response(await image(), { headers: { "Content-Type": "image/png" } });
}

/** The files of `event`, as the engine lists them. */
export const filesOf = (event: ChatEvent) =>
  idsOf(event, false).flatMap((id) => {
    const file = files.get(id);
    return file === undefined
      ? []
      : [{ name: file.name, kind: file.type, size: 48_200, truncated: false }];
  });
