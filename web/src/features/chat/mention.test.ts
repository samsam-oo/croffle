import { describe, expect, it } from "vitest";

import { addressTo, mentionOf, recipientOf } from "./mention";

const scout = { id: 1, name: "Scout" };
const ann = { id: 3, name: "Ann" };
const annLee = { id: 4, name: "Ann Lee" };
const twin = { id: 5, name: "Scout" };
const hash = { id: 6, name: "#7" };

describe("mentions in a group", () => {
  it("names a participant by ID where the name alone could mean another", () => {
    const people = [scout, ann, annLee, hash];
    expect(mentionOf(annLee, people)).toBe("@Ann Lee");
    expect(mentionOf(ann, people)).toBe("@#3");
    expect(mentionOf(hash, people)).toBe("@#6");
    expect(mentionOf(scout, [scout, twin])).toBe("@#1");
    expect(mentionOf(scout, people)).toBe("@Scout");
  });

  it("reads the leading mention as the engine does, the longest name first", () => {
    const people = [scout, ann, annLee];
    expect(recipientOf("hello", people)).toBe(scout);
    expect(recipientOf("@Ann Lee hi", people)).toBe(annLee);
    expect(recipientOf("@Ann hi", people)).toBe(ann);
    expect(recipientOf("@Ann", people)).toBe(ann);
    expect(recipientOf("@#4 hi", people)).toBe(annLee);
    expect(recipientOf("  @Ann\nhi", people)).toBe(ann);
    expect(recipientOf("@Annie hi", people)).toBeNull();
    expect(recipientOf("@#9 hi", people)).toBeNull();
    expect(recipientOf("@", people)).toBeNull();
    expect(recipientOf("mail me@Ann", people)).toBe(scout);
  });

  it("replaces a mention already at the start", () => {
    const people = [scout, ann, annLee];
    expect(addressTo("@Ann Lee  ship it", scout, people)).toBe(
      "@Scout ship it",
    );
    expect(addressTo("@#3 ship it", annLee, people)).toBe("@Ann Lee ship it");
    expect(addressTo("ship it", ann, people)).toBe("@#3 ship it");
    expect(addressTo("@Nobody ship it", scout, people)).toBe(
      "@Scout @Nobody ship it",
    );
    expect(addressTo("", scout, people)).toBe("@Scout ");
  });
});
