import type { ReactNode } from "react";

import { cn } from "../../ui";
import type { SentImage } from "../connection";
import { useThumbnail } from "./thumbnails";

/**
 * `image` in the tile around it, which has to be positioned. What shows is a
 * small copy, `children` until it is made; over it lies the picture itself,
 * clear and so never painted, for what the user does with it: its menu and
 * dragging it out take the picture, not the copy.
 */
export function Thumbnail({
  image: { image, url },
  decorative = false,
  className,
  children,
}: {
  readonly image: SentImage;
  /** Only shows: the picture has neither a menu nor can it be dragged. */
  readonly decorative?: boolean;
  readonly className: string;
  readonly children: ReactNode;
}) {
  const small = useThumbnail(image);
  if (small === undefined) return children;
  if (small === null) {
    return (
      <img
        src={url}
        alt=""
        data-picture={decorative ? undefined : ""}
        className={cn(className)}
      />
    );
  }
  return (
    <>
      <img src={small} alt="" className={cn(className)} />
      {decorative ? null : (
        <img
          src={url}
          alt=""
          data-picture=""
          className="absolute inset-0 h-full w-full object-cover opacity-0"
        />
      )}
    </>
  );
}
