import { act, renderHook } from "@testing-library/react";
import { assert, expect, it } from "vitest";

import { useFixtureEngine } from "./fixtures";

it("organizes manually mixed siblings without more filing and restores both orders", async () => {
  const { result, unmount } = renderHook(useFixtureEngine);
  try {
    const { changeTree } = result.current;
    assert.isDefined(changeTree);
    await act(async () => {
      await changeTree({ op: "organize" });
      // Put Launch inside Operations, below both of its chats.
      await changeTree(
        { op: "move", kind: "folder", id: 2, folder_id: 1 },
        {
          op: "reorder",
          kind: "folder",
          id: 2,
          target_kind: "chat",
          target_id: 7,
          after: true,
        },
        {
          op: "reorder",
          kind: "chat",
          id: 14,
          target_kind: "folder",
          target_id: 1,
          after: false,
        },
      );
    });
    const before = result.current.tree;
    let undo = 0;
    await act(async () => {
      undo = await changeTree({ op: "organize" });
    });
    expect(undo).toBeGreaterThan(0);
    const after = result.current.tree;
    expect(after?.chats).toEqual(before?.chats);
    expect(after?.folders).toEqual(before?.folders);
    const rows = after?.order?.map(({ kind, id }) => `${kind}:${String(id)}`);
    expect(
      rows?.filter((row) => ["folder:1", "chat:14"].includes(row)),
    ).toEqual(["folder:1", "chat:14"]);
    expect(
      rows?.filter((row) => ["folder:2", "chat:6", "chat:7"].includes(row)),
    ).toEqual(["folder:2", "chat:6", "chat:7"]);
    await act(async () => {
      await changeTree({ op: "undo_organize", id: undo });
    });
    expect(result.current.tree).toEqual(before);
  } finally {
    unmount();
  }
});
