import { describe, expect, it } from "vitest";

import { parkPane } from "./paneSlide";

describe("A parked pane", () => {
  it("is marked until the last one that holds it lets go", () => {
    const pane = document.createElement("div");
    const rests = parkPane(pane);
    const slides = parkPane(pane);
    expect(pane).toHaveAttribute("data-parked");
    slides();
    expect(pane).toHaveAttribute("data-parked");
    rests();
    expect(pane).not.toHaveAttribute("data-parked");
  });
});
