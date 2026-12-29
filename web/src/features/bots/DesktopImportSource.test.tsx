import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { DesktopImportSource } from "./DesktopImportSource";

const hermes = { id: "hermes", label: "Hermes Agent" };
const maus = { id: ".openmausbot/fake-bot_1", label: "OpenMausBot · Pip" };

it.each([
  { selected: hermes, offered: true },
  { selected: maus, offered: false },
])(
  "offers chat history only where it can be imported: $selected.label",
  ({ selected, offered }) => {
    render(
      <DesktopImportSource
        choice={{
          bots: [hermes, maus],
          selected,
          history: false,
          problem: null,
        }}
        loading={false}
        disabled={false}
        manual={false}
        onChange={vi.fn()}
        onLoad={vi.fn()}
        onManual={vi.fn()}
        onRetry={vi.fn()}
      />,
    );
    expect(screen.queryAllByRole("checkbox")).toHaveLength(offered ? 1 : 0);
    expect(screen.getByRole("button", { name: "Load bot" })).toBeEnabled();
  },
);
