import { invoke } from "@tauri-apps/api/core";

/** A window of another app, in physical pixels (from the Rust side). */
export interface WinRect {
  id: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The top edge she's sitting on: a window's, or a desktop icon's / taskbar button's. */
export interface Ledge {
  /** Window handle (window ledges only; -1 otherwise). */
  id: number;
  top: number;
  left: number;
  right: number;
  /** Missing = a window edge. */
  kind?: "window" | "icon" | "taskbar" | "player";
  /** Icon/button rectangle, to check it's still in the same place. */
  rect?: { x: number; y: number; w: number; h: number };
}

export type Area = { x: number; y: number; w: number; h: number };

export interface Me {
  /** Our window's position and size. */
  x: number;
  y: number;
  winW: number;
  winH: number;
  /** The character's box: centered horizontally, standing on the window's bottom edge. */
  charW: number;
  charH: number;
  /** How far below the edge our window's bottom sits (legs dangling over it). */
  sink: number;
}

export interface Spot {
  ledge: Ledge;
  /** Where our window goes so the character sits there. */
  x: number;
  y: number;
}

/** Other apps' windows, topmost first. Empty if the platform isn't supported. */
export function listWindows(): Promise<WinRect[]> {
  return invoke<WinRect[]>("list_windows").catch(() => []);
}

/** Where that window is now, or null once it's closed, hidden or minimized. */
export function windowRect(id: number): Promise<WinRect | null> {
  return invoke<WinRect | null>("window_rect", { id }).catch(() => null);
}

/** True if the window still has exactly the edge we're sitting on. */
export function ledgeStillThere(ledge: Ledge, r: WinRect | null): boolean {
  return !!r && r.y === ledge.top && r.x === ledge.left && r.x + r.w === ledge.right;
}

function overlaps(a: Area, b: WinRect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

/**
 * The nearest top edge she can sit on: on this monitor, with room above it
 * for her, and not covered by any window higher in the z-order.
 * `windows` must be topmost first, as `listWindows` returns them.
 */
export function pickLedge(windows: WinRect[], me: Me, area: Area): Spot | null {
  const myCx = me.x + me.winW / 2;
  const myFeet = me.y + me.winH - me.sink;
  // Her window has to stay inside the work area, like everywhere else.
  const minCx = area.x + me.winW / 2;
  const maxCx = area.x + area.w - me.winW / 2;
  const areaBottom = area.y + area.h;

  let best: Spot | null = null;
  let bestDist = Infinity;

  windows.forEach((r, i) => {
    const top = r.y;
    // Room above for her, and clearly above the floor (taskbar line).
    if (top - me.charH < area.y || top > areaBottom - me.charH / 2) return;

    const lo = Math.max(r.x + me.charW / 2, minCx);
    const hi = Math.min(r.x + r.w - me.charW / 2, maxCx);
    if (lo > hi) return;

    const above = windows.slice(0, i);
    const clamp = (v: number) => Math.min(hi, Math.max(lo, v));
    // Closest point first, then a few fallbacks in case that spot is covered.
    for (const cx of [clamp(myCx), (lo + hi) / 2, lo, hi]) {
      // Her body plus a sliver of the edge she sits on must be visible.
      const body: Area = { x: cx - me.charW / 2, y: top - me.charH, w: me.charW, h: me.charH + 4 };
      if (above.some((w) => overlaps(body, w))) continue;

      const dist = Math.hypot(cx - myCx, top - myFeet);
      if (dist < bestDist) {
        bestDist = dist;
        best = {
          ledge: { id: r.id, top, left: r.x, right: r.x + r.w },
          x: Math.round(cx - me.winW / 2),
          y: Math.round(top - me.winH + me.sink),
        };
      }
      break;
    }
  });
  return best;
}
