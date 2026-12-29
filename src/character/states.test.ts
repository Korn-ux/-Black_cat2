import { afterEach, describe, expect, it, vi } from "vitest";
import { DURATION, durationOf, pickNext, type CharState } from "./states";

afterEach(() => vi.restoreAllMocks());

describe("durationOf", () => {
  it("stays within the state's range, in milliseconds", () => {
    for (const r of [0, 0.5, 0.999]) {
      vi.spyOn(Math, "random").mockReturnValue(r);
      const ms = durationOf("sit");
      expect(ms).toBeGreaterThanOrEqual(DURATION.sit[0] * 1000);
      expect(ms).toBeLessThanOrEqual(DURATION.sit[1] * 1000);
    }
  });

  it("keeps physics states until something ends them", () => {
    expect(durationOf("grabbed")).toBe(Infinity);
    expect(durationOf("fall")).toBe(Infinity);
  });
});

describe("pickNext", () => {
  it("always wakes up through idle", () => {
    expect(pickNext("sleep", 3)).toBe("idle");
    expect(pickNext("sleep", 14)).toBe("idle");
  });

  it("never repeats the current state", () => {
    const states: CharState[] = ["idle", "walk", "sit", "perch", "laydown", "dance", "music"];
    for (const s of states) {
      for (let i = 0; i < 200; i++) expect(pickNext(s, 12)).not.toBe(s);
    }
  });

  it("only picks autonomous states", () => {
    const allowed = new Set(["idle", "walk", "sit", "perch", "laydown", "sleep", "dance", "music"]);
    for (let i = 0; i < 500; i++) expect(allowed.has(pickNext("idle", i % 24))).toBe(true);
  });

  it("sleeps more at night than by day", () => {
    let night = 0;
    let day = 0;
    for (let i = 0; i < 4000; i++) {
      if (pickNext("idle", 2) === "sleep") night++;
      if (pickNext("idle", 14) === "sleep") day++;
    }
    expect(night).toBeGreaterThan(day * 3);
  });
});
