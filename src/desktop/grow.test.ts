import { describe, expect, it } from "vitest";
import { CHAT_H, CHAT_W, chatSize, pageIs, regrow } from "./grow";

const area = { x: 0, y: 0, w: 1920, h: 1040 };
const base = { w: 300, h: 440 };

describe("chat window size", () => {
  it("grows to the chat size on a big screen", () => {
    expect(chatSize(base, 1040, area, 1)).toEqual({ w: CHAT_W, h: CHAT_H });
    expect(chatSize({ w: 450, h: 660 }, 1040, area, 1.5)).toEqual({ w: CHAT_W * 1.5, h: 1040 });
  });

  it("stops at the top of the screen and the screen width", () => {
    // Sitting on a window edge 500px down: only 500px of room above her feet.
    expect(chatSize(base, 500, area, 1).h).toBe(500);
    expect(chatSize(base, 500, { ...area, y: 100 }, 1).h).toBe(440 + 0); // never below her normal height
    expect(chatSize(base, 1040, { ...area, w: 600 }, 1).w).toBe(600);
  });
});

describe("regrow", () => {
  it("keeps her feet in the same spot", () => {
    const from = { w: 300, h: 440 };
    const to = { w: 720, h: 820 };
    const p = regrow(1000, 600, from, to);
    expect(p).toEqual({ x: 790, y: 220 });
    expect(p.x + to.w / 2).toBe(1000 + from.w / 2);
    expect(p.y + to.h).toBe(600 + from.h);
    // And back again.
    expect(regrow(p.x, p.y, to, from)).toEqual({ x: 1000, y: 600 });
  });
});

describe("pageIs", () => {
  it("matches the window size in physical px, allowing rounding", () => {
    // 720x820 logical at 125% = 900x1025 physical.
    expect(pageIs({ w: 900, h: 1025 }, { w: 720, h: 820 }, 1.25)).toBe(true);
    expect(pageIs({ w: 901, h: 1024 }, { w: 720, h: 820 }, 1.25)).toBe(true);
    // Still the small window.
    expect(pageIs({ w: 900, h: 1025 }, { w: 300, h: 440 }, 1.25)).toBe(false);
  });
});
