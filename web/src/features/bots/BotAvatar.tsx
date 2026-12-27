import { type ReactNode, useRef } from "react";
import { cn } from "../../ui";
import { useBotPhoto } from "./BotPhotos";

/**
 * Bot avatars are small round landscape prints: paper, a tinted sky, and
 * layers of one ink at a few fixed strengths, like a single-color block
 * print. Every scene is drawn on a 40×40 grid with shapes broad enough to
 * read at 32px.
 */
const SKY = 0.18;
const FAR = 0.42;
const MID = 0.7;

/** Ink colors, as whole classes; the ink is the SVG's `currentColor`. */
const inks = [
  "text-avatar-clay",
  "text-avatar-plum",
  "text-avatar-blue",
  "text-avatar-ochre",
  "text-avatar-pine",
] as const;

interface Layer {
  readonly d: string;
  readonly opacity?: number;
}

/** A layer of ink at the given strength. */
function Ink({ d, opacity = 1 }: Layer) {
  return <path d={d} fill="currentColor" fillOpacity={opacity} />;
}

/** Bare paper showing through the ink: sun, snow, water glints. */
function Paper({ d, opacity = 1 }: Layer) {
  return <path d={d} className="fill-avatar-paper" fillOpacity={opacity} />;
}

/** A disc as a path, so scenes only need `Ink` and `Paper`. */
function disc(cx: number, cy: number, r: number): string {
  return `M${String(cx - r)} ${String(cy)}a${String(r)} ${String(r)} 0 1 0 ${String(2 * r)} 0a${String(r)} ${String(r)} 0 1 0 ${String(-2 * r)} 0Z`;
}

const FULL = "M0 0H40V40H0Z";

/** Paper under a tinted sky: the ground most scenes are printed on. */
function Sky() {
  return (
    <>
      <Paper d={FULL} />
      <Ink d={FULL} opacity={SKY} />
    </>
  );
}

const scenes: readonly ReactNode[] = [
  // Lake: a snow-capped peak over still water.
  <>
    <Sky />
    <Paper d={disc(30, 10, 3.5)} />
    <Ink d="M3 27L15 10L21 18L25 14L37 27Z" opacity={MID} />
    <Paper d="M15 10L12.2 14L14 13.2L15.6 14.6L18 14Z" />
    <Ink d="M0 27H40V40H0Z" />
    <Paper d="M9.75 30H21.25a.75.75 0 0 1 0 1.5H9.75a.75.75 0 0 1 0-1.5Z" />
    <Paper d="M17.75 33.75H29.25a.75.75 0 0 1 0 1.5H17.75a.75.75 0 0 1 0-1.5Z" />
    <Paper d="M12.75 37.25H19.25a.75.75 0 0 1 0 1.5H12.75a.75.75 0 0 1 0-1.5Z" />
  </>,
  // Night: a crescent moon and stars over two ranges.
  <>
    <Paper d={FULL} />
    <Ink d={FULL} />
    <Paper d={disc(27, 12, 5)} />
    <Ink d={disc(29.6, 10.4, 4.4)} />
    <Paper d={disc(9, 10, 1.1)} opacity={MID} />
    <Paper d={disc(15, 16, 1.1)} opacity={MID} />
    <Paper d={disc(6, 19, 1.1)} opacity={MID} />
    <Paper d="M0 28L10 19L18 25L27 18L40 29V40H0Z" opacity={FAR} />
    <Paper d="M0 34L11 27L21 32L30 27L40 33V40H0Z" opacity={SKY} />
  </>,
  // Ridge: a sun behind a snowy range and a dark foreground ridge.
  <>
    <Sky />
    <Paper d={disc(27, 12, 5)} />
    <Ink d="M0 25L9 16L15 21L25 10L40 24V40H0Z" opacity={FAR} />
    <Paper d="M25 10L21.4 14L23.6 13.2L25.2 14.6L27 13.2L28.6 13.4Z" />
    <Ink d="M0 31L8 25L15 29L26 21L40 30V40H0Z" />
  </>,
  // Pines: three firs on a hill under the moon.
  <>
    <Sky />
    <Paper d={disc(11, 11, 4)} />
    <Ink d="M0 26Q18 15 40 24V40H0Z" opacity={FAR} />
    <Ink d="M12 21L15 27H13.8L16.4 32H7.6L10.2 27H9Z" opacity={MID} />
    <Ink d="M34 19L37 25H35.8L38.4 30H29.6L32.2 25H31Z" opacity={MID} />
    <Ink d="M0 34Q20 28 40 33V40H0Z" />
    <Ink d="M26 11L30.5 19H28.5L32.5 26H29.5L33.5 32H18.5L22.5 26H19.5L23.5 19H21.5Z" />
  </>,
  // Dunes: a low sun setting between rolling hills.
  <>
    <Paper d={FULL} />
    <Ink d={FULL} opacity={FAR} />
    <Paper d={disc(20, 23, 9)} />
    <Ink d="M0 27C8 22 15 22 22 26C28 29 34 23 40 24V40H0Z" opacity={MID} />
    <Ink d="M0 33C10 27 22 27 30 31C34 33 37 32 40 31V40H0Z" />
  </>,
  // Valley: a river winding out of the hills.
  <>
    <Sky />
    <Paper d={disc(11, 11, 4)} />
    <Ink d="M0 22L7 15L13 19L22 11L31 19L40 15V40H0Z" opacity={FAR} />
    <Ink d="M0 25Q20 21 40 25V40H0Z" />
    <Paper d="M20 23C20 27 13 29 13 33C13 36 19 38 20 40H29C27 37 20.5 35.5 21 32C21.5 28.5 23 26 22 23Z" />
  </>,
  // Sea: a high sun, a far island, and breaking waves.
  <>
    <Sky />
    <Ink d={disc(14, 14, 6)} opacity={MID} />
    <Ink d="M24 25Q30 19 37 25Z" opacity={FAR} />
    <Ink d="M0 25H40V40H0Z" />
    <Paper d="M6 30Q10 27.5 14 30Q10 29 6 30Z" />
    <Paper d="M20 34Q24 31.5 28 34Q24 33 20 34Z" />
    <Paper d="M27 29Q30.5 27 34 29Q30.5 28.2 27 29Z" />
  </>,
  // Grove: a round tree in terraced fields.
  <>
    <Sky />
    <Paper d={disc(30, 11, 4)} />
    <Ink d="M0 24Q20 19 40 24V40H0Z" opacity={FAR} />
    <Ink d="M0 30Q20 25 40 30V40H0Z" opacity={MID} />
    <Ink d={disc(24, 21, 3.2)} opacity={MID} />
    <Ink d="M23.3 22H24.7V28H23.3Z" opacity={MID} />
    <Ink d="M0 36Q20 32 40 36V40H0Z" />
    <Ink d="M13 18H15.4V31H13Z" />
    <Ink d={disc(14.2, 15, 6.5)} />
  </>,
];

/**
 * Seed of the name hash. Any fixed value keeps avatars stable; this one
 * gives the sample bots (Juniper, Maple, Atlas, Wren, Quill, croffle) six
 * different scenes and the five listed ones five different inks.
 */
const SEED = 1879;

/** FNV-1a over the name's code points, finished with the murmur3 mixer. */
function hash(name: string): number {
  let h = (0x811c9dc5 ^ SEED) >>> 0;
  for (const char of name) {
    h = Math.imul(h ^ (char.codePointAt(0) ?? 0), 0x01000193);
  }
  h ^= h >>> 16;
  h = Math.imul(h, 0x85ebca6b);
  h ^= h >>> 13;
  h = Math.imul(h, 0xc2b2ae35);
  h ^= h >>> 16;
  return h >>> 0;
}

/**
 * A bot's own photo when available, otherwise its name's landscape print.
 * The bot name is rendered separately as text.
 */
export function BotAvatar({
  name,
  botId,
  photo: override,
  size = "md",
}: {
  readonly name: string;
  /** Only the paired user's own bot, never a remote room member's ID. */
  readonly botId?: number | undefined;
  /** Only an inline JPEG from the paired engine or the profile editor. */
  readonly photo?: string;
  readonly size?: "sm" | "md" | "lg" | "xl" | "header";
}) {
  const target = useRef<HTMLSpanElement>(null);
  const cached = useBotPhoto(
    override === undefined ? botId : undefined,
    target,
  );
  const photo = override ?? cached;
  const h = photo === "" ? hash(name) : 0;
  return (
    <span
      ref={target}
      aria-hidden="true"
      className={cn(
        "flex shrink-0 overflow-hidden rounded-full select-none",
        size === "sm" && "h-5 w-5",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-10 w-10",
        size === "xl" && "h-20 w-20",
        size === "header" &&
          `
            h-8 w-8
            sm:h-10 sm:w-10
          `,
        photo === "" && inks[Math.floor(h / scenes.length) % inks.length],
      )}
    >
      {photo === "" ? (
        <svg viewBox="0 0 40 40" className="h-full w-full">
          {scenes[h % scenes.length]}
        </svg>
      ) : (
        <img
          alt=""
          src={`data:image/jpeg;base64,${photo}`}
          className="h-full w-full object-cover"
        />
      )}
    </span>
  );
}
