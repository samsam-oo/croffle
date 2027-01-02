import { ImageOff, LoaderCircle } from "lucide-react";
import { useState, type ReactNode, type RefObject } from "react";

import { useT } from "../../../i18n";
import { Button } from "../../../ui";
import type { SentImage } from "../../connection";
import { usePictures } from "../images";
import { ImageViewer } from "../ImageViewer";
import { Thumbnail } from "../Thumbnail";
import { useNear } from "../useNear";
import { optionPlace } from "./pictures";
import type { Option, Question } from "./types";

export interface OptionPictures {
  /**
   * The picture of an option: null when it failed, undefined on its way.
   * `none` for an option without one.
   */
  readonly imageOf: (option: Option) => SentImage | null | undefined | "none";
  /** The small picture at the end of an option; a press opens it. */
  readonly small: (option: Option) => ReactNode;
  /** Opens the picture of an option, or loads one that failed again. */
  readonly press: (option: Option) => void;
  /** The picture that is open, with the way to pick its option. */
  readonly viewer: ReactNode;
}

/**
 * The pictures of the options of one question, from any messages of the bot.
 * They load while `area`, which is around the options, is in sight.
 */
export function useOptionPictures(
  question: Question,
  options: readonly Option[],
  deviceKey: string,
  area: RefObject<HTMLElement | null>,
  onPick: (id: string) => void,
): OptionPictures {
  const t = useT();
  const near = useNear(area);
  const [shown, setShown] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const pictured = options.flatMap((option) => {
    const place = optionPlace(question, option);
    return place === null ? [] : [{ option, place }];
  });
  const places = new Map(
    pictured.map(({ option, place }) => [option.id, place]),
  );
  const { images, retry } = usePictures(
    { key: deviceKey },
    [...places.values()],
    near === true || open,
  );
  const index = Math.max(
    0,
    pictured.findIndex(({ option }) => option.id === shown),
  );
  const current = pictured[index];
  const url = images.get(current?.place ?? "");

  const imageOf: OptionPictures["imageOf"] = ({ id }) => {
    const place = places.get(id);
    return place === undefined ? "none" : images.get(place);
  };
  const press = (option: Option) => {
    if (imageOf(option) === null) {
      retry(places.get(option.id) ?? "");
    } else {
      setShown(option.id);
      setOpen(true);
    }
  };
  return {
    imageOf,
    press,
    small: (option) => {
      const image = imageOf(option);
      if (image === "none") return null;
      const waiting = (
        <span className="flex picture-tile items-center justify-center">
          {image === null ? (
            <ImageOff aria-hidden="true" className="size-5" />
          ) : (
            <LoaderCircle
              aria-hidden="true"
              className="size-5 sign-in-spinner"
            />
          )}
        </span>
      );
      return (
        <Button
          variant="ghost"
          data-picture-of={option.id}
          aria-haspopup={image === null ? undefined : "dialog"}
          aria-label={t(
            image === null
              ? "chatAsking.picture.retryOf"
              : "chatAsking.picture.openOf",
            { option: option.label },
          )}
          className="
            absolute inset-y-0 right-2 my-auto self-center overflow-hidden
            rounded-lg bg-surface-sunken p-0
          "
          onClick={() => {
            press(option);
          }}
        >
          {image === null || image === undefined ? (
            waiting
          ) : (
            <Thumbnail image={image} className="picture-tile object-contain">
              {waiting}
            </Thumbnail>
          )}
        </Button>
      );
    },
    viewer:
      current === undefined ? null : (
        <ImageViewer
          open={open}
          onOpenChange={setOpen}
          index={index}
          count={pictured.length}
          onIndexChange={(next) => {
            setShown(pictured[next]?.option.id ?? null);
          }}
          url={url === null ? null : url?.url}
          onRetry={() => {
            retry(current.place);
          }}
          alone={t("chatAsking.picture.of", { option: current.option.label })}
          description={t("chatAsking.picture.list", {
            question: question.title,
          })}
          choice={{
            title: question.title,
            label: current.option.label,
            onChoose: () => {
              onPick(current.option.id);
              setOpen(false);
            },
          }}
          onReturnFocus={() => {
            area.current
              ?.querySelector<HTMLElement>(
                `[data-picture-of="${current.option.id}"]`,
              )
              ?.focus();
          }}
        />
      ),
  };
}
