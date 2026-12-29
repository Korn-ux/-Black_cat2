import { describe, expect, it } from "vitest";
import type { Area, Me, Spot } from "./ledges";
import { choosePerch, iconCovered, perchSpots, perchStillThere, perchTop, type Perch } from "./perches";

const area: Area = { x: 0, y: 0, w: 1920, h: 1040 };
const me: Me = { x: 100, y: 600, winW: 300, winH: 440, charW: 120, charH: 200, sink: 20 };
const icon: Perch = { kind: "icon", key: "a", x: 20, y: 300, w: 80, h: 90 };
const button: Perch = { kind: "taskbar", key: "b", x: 900, y: 1040, w: 48, h: 40 };

describe("perchTop", () => {
  it("is the icon's top, or the middle half of a taskbar button", () => {
    expect(perchTop(icon)).toBe(300);
    expect(perchTop(button)).toBe(1050);
  });
});

describe("iconCovered", () => {
  it("detects a window over the icon", () => {
    expect(iconCovered(icon, [{ id: 1, x: 0, y: 0, w: 50, h: 400 }])).toBe(true);
    expect(iconCovered(icon, [{ id: 1, x: 200, y: 0, w: 50, h: 400 }])).toBe(false);
  });
});

describe("perchSpots", () => {
  it("lists visible perches nearest first", () => {
    const spots = perchSpots([button, icon], [], me, area);
    // Her feet are near the taskbar, so the button (~675px away) beats the icon (~745px).
    expect(spots.map((s) => s.ledge.kind)).toEqual(["taskbar", "icon"]);
    expect(spots[1].y + me.winH - me.sink).toBe(300);
  });

  it("drops covered icons and icons in the top row, keeps taskbar buttons", () => {
    const top: Perch = { ...icon, key: "t", y: 10 };
    const cover = { id: 1, x: 0, y: 0, w: 1920, h: 1040 };
    expect(perchSpots([icon, top, button], [cover], me, area).map((s) => s.ledge.kind)).toEqual(["taskbar"]);
  });
});

describe("perchStillThere", () => {
  it("is true only while the same perch is there and uncovered", () => {
    const [spot] = perchSpots([icon], [], me, area);
    expect(perchStillThere(spot.ledge, [icon], [])).toBe(true);
    expect(perchStillThere(spot.ledge, [{ ...icon, x: 21 }], [])).toBe(false);
    expect(perchStillThere(spot.ledge, [icon], [{ id: 1, x: 0, y: 0, w: 100, h: 400 }])).toBe(false);
  });
});

describe("choosePerch", () => {
  const win: Spot = { ledge: { id: 3, top: 400, left: 0, right: 500 }, x: 0, y: 0 };
  const spots = perchSpots([icon, button], [], me, area);

  it("returns null when nothing is available", () => {
    expect(choosePerch(null, [])).toBeNull();
  });

  it("follows the weights: window, then icon, then taskbar", () => {
    // Total weight 1.0: window 0–0.35, icon 0.35–0.8, taskbar 0.8–1.
    const at = (r: number) => choosePerch(win, spots, () => r);
    expect(at(0.1)).toBe(win);
    expect(at(0.5)?.ledge.kind).toBe("icon");
    expect(at(0.95)?.ledge.kind).toBe("taskbar");
  });
});
