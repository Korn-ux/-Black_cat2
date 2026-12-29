import { describe, expect, it } from "vitest";
import { dropSpot, type Drop } from "./drop";
import type { Area, WinRect } from "./ledges";
import type { Perch } from "./perches";

const area: Area = { x: 0, y: 0, w: 1920, h: 1040 };
const drop = (cx: number, feet: number): Drop => ({ cx, feet, winW: 300, winH: 440, sink: 20, charW: 120, reach: 60 });
const win: WinRect = { id: 5, x: 400, y: 500, w: 600, h: 300 };

describe("dropSpot", () => {
  it("catches her on a window edge near her feet", () => {
    const spot = dropSpot(drop(700, 510), [win], [], area)!;
    expect(spot.ledge.id).toBe(5);
    expect(spot.x).toBe(700 - 150);
    expect(spot.y).toBe(500 - 440 + 20);
  });

  it("lets her fall when nothing is within reach", () => {
    expect(dropSpot(drop(700, 300), [win], [], area)).toBeNull();
  });

  it("ignores an edge hidden under a window above it", () => {
    const above: WinRect = { id: 9, x: 300, y: 200, w: 800, h: 500 };
    expect(dropSpot(drop(700, 510), [above, win], [], area)).toBeNull();
  });

  it("prefers the nearer seat: an icon beats a farther window edge", () => {
    const icon: Perch = { kind: "icon", key: "i", x: 1500, y: 300, w: 80, h: 90 };
    expect(dropSpot(drop(1540, 305), [win], [icon], area)?.ledge.kind).toBe("icon");
  });

  it("skips a covered icon", () => {
    const icon: Perch = { kind: "icon", key: "i", x: 500, y: 600, w: 80, h: 90 };
    expect(dropSpot(drop(540, 600), [win], [icon], area)).toBeNull();
  });
});
