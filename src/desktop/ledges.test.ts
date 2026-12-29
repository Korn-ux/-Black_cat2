import { describe, expect, it } from "vitest";
import { ledgeStillThere, pickLedge, type Area, type Me, type WinRect } from "./ledges";

const area: Area = { x: 0, y: 0, w: 1920, h: 1040 };
// Her window 300×440, standing near the bottom-left of the screen.
const me: Me = { x: 100, y: 600, winW: 300, winH: 440, charW: 120, charH: 200, sink: 20 };

describe("pickLedge", () => {
  it("returns null with no windows", () => {
    expect(pickLedge([], me, area)).toBeNull();
  });

  it("sits on a window's top edge, as close to her as possible", () => {
    const win: WinRect = { id: 7, x: 500, y: 400, w: 600, h: 400 };
    const spot = pickLedge([win], me, area)!;
    expect(spot.ledge).toEqual({ id: 7, top: 400, left: 500, right: 1100 });
    // Her middle clamps to the nearest usable point on that edge.
    expect(spot.x + me.winW / 2).toBe(500 + me.charW / 2);
    // Her window's bottom hangs `sink` px below the edge.
    expect(spot.y + me.winH - me.sink).toBe(400);
  });

  it("skips an edge with no room above it", () => {
    const win: WinRect = { id: 1, x: 500, y: 50, w: 600, h: 400 };
    expect(pickLedge([win], me, area)).toBeNull();
  });

  it("skips a window narrower than her", () => {
    const win: WinRect = { id: 1, x: 500, y: 400, w: 80, h: 300 };
    expect(pickLedge([win], me, area)).toBeNull();
  });

  it("skips an edge covered by a window above it", () => {
    const below: WinRect = { id: 2, x: 500, y: 400, w: 300, h: 300 };
    const above: WinRect = { id: 1, x: 400, y: 300, w: 600, h: 500 };
    expect(pickLedge([above, below], me, area)?.ledge.id).toBe(1);
  });
});

describe("ledgeStillThere", () => {
  const ledge = { id: 7, top: 400, left: 500, right: 1100 };

  it("is true for the same edge", () => {
    expect(ledgeStillThere(ledge, { id: 7, x: 500, y: 400, w: 600, h: 10 })).toBe(true);
  });

  it("is false once the window moved, resized or closed", () => {
    expect(ledgeStillThere(ledge, { id: 7, x: 501, y: 400, w: 600, h: 10 })).toBe(false);
    expect(ledgeStillThere(ledge, { id: 7, x: 500, y: 400, w: 650, h: 10 })).toBe(false);
    expect(ledgeStillThere(ledge, null)).toBe(false);
  });
});
