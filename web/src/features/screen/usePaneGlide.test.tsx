import { act, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { moveWindow } from "./dock";
import { usePaneGlide } from "./usePaneGlide";

/** The width of the chat, which the window beside it takes from. */
let width = 1000;
let reduced = false;
let motions: { readonly name: string; readonly from: string }[] = [];

/** A chat of the pane with the parts a header has. */
function Pane() {
  const pane = useRef<HTMLElement>(null);
  const plate = useRef<HTMLDivElement>(null);
  usePaneGlide(pane, plate);
  return (
    <>
      <div ref={plate} data-testid="plate" />
      <main ref={pane}>
        <div data-testid="frame">
          <section>
            <header>
              <div data-testid="lead" />
              <h2 data-testid="heading">Chat</h2>
              <div>
                <div data-testid="actions" />
              </div>
            </header>
            <div data-testid="log" />
          </section>
        </div>
      </main>
    </>
  );
}

/** The window comes to the side of the chat, or leaves it. */
const resize = (to: number) => {
  act(() => {
    moveWindow(() => {
      width = to;
    });
  });
};

beforeEach(() => {
  width = 1000;
  reduced = false;
  motions = [];
  vi.stubGlobal("matchMedia", () => ({ matches: reduced }));
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: HTMLElement) {
      switch (this.dataset["testid"]) {
        case "lead":
          return new DOMRect(0, 0, 80, 40);
        case "heading":
          return new DOMRect(width / 2 - 100, 0, 200, 40);
        case "actions":
          return new DOMRect(width - 60, 0, 60, 40);
        default:
          return new DOMRect(0, 0, width, 800);
      }
    },
  );
  HTMLElement.prototype.animate = function (keyframes) {
    if (keyframes !== null && "transform" in keyframes) {
      motions.push({
        name: this.dataset["testid"] ?? "",
        from: (keyframes["transform"] as string[])[0] ?? "",
      });
    }
    return { cancel: () => undefined } as unknown as Animation;
  };
  onTestFinished(() => {
    Reflect.deleteProperty(HTMLElement.prototype, "animate");
  });
});

describe("the chat beside the window", () => {
  it("goes to its new width from where each part showed", () => {
    render(<Pane />);
    resize(600);
    expect(motions).toEqual([
      { name: "heading", from: "translateX(200px)" },
      { name: "actions", from: "translateX(400px)" },
      { name: "log", from: "translateX(200px)" },
      {
        name: "plate",
        from: `translate(0px, 0px) scale(${String(1000 / 600)}, 1)`,
      },
    ]);
    expect(screen.getByTestId("frame").style.overflow).toBe("visible");

    // Wider again, its own surface is there at once.
    motions = [];
    resize(1000);
    expect(motions.map(({ name }) => name)).toEqual([
      "heading",
      "actions",
      "log",
    ]);
    expect(screen.getByTestId("frame").style.overflow).toBe("");
  });

  it("stays still while its width stays, and with reduced motion", () => {
    render(<Pane />);
    resize(1000);
    reduced = true;
    resize(600);
    expect(motions).toEqual([]);
  });
});
