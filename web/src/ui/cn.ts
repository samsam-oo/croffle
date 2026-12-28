import { clsx, type ClassValue } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

/**
 * tailwind-merge taught the custom token scales from tokens.css, so that a
 * later class wins over an earlier one of the same kind (e.g. `z-base` vs
 * `z-modal`, `text-sm` vs `text-base`) while colors stay separate from sizes.
 */
const twMerge = extendTailwindMerge({
  override: {
    theme: {
      text: ["xs", "sm", "base", "lg", "xl", "2xl", "3xl"],
      font: ["sans", "mono"],
      "font-weight": ["normal", "medium", "semibold"],
      leading: ["tight", "snug", "normal"],
      tracking: ["tight", "normal", "wide"],
      radius: ["sm", "md", "lg", "xl", "2xl"],
      shadow: ["sm", "md"],
      ease: ["standard", "enter", "exit"],
      animate: [
        "fade-in",
        "fade-out",
        "dialog-in",
        "dialog-out",
        "pop-in",
        "rise-in",
        "send-in",
        "pane-in",
        "pane-out",
        "sheet-in",
        "sheet-out",
        "sheet-fade-out",
        "sheet-hold",
        "sheet-side-fade-out",
        "sheet-side-hold",
      ],
      breakpoint: ["sm", "md", "lg", "xl"],
    },
    classGroups: {
      z: [{ z: ["base", "sticky", "overlay", "modal", "toast"] }],
    },
  },
});

/** Composes class names; later Tailwind classes override earlier ones. */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}
