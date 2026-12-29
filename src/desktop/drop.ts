import type { Area, Ledge, Spot, WinRect } from "./ledges";
import { iconCovered, perchTop, type Perch } from "./perches";

/** Where she was let go, in physical px. */
export interface Drop {
  /** Her middle, horizontally. */
  cx: number;
  /** Bottom of her body (where she'd touch a ledge). */
  feet: number;
  winW: number;
  winH: number;
  /** How deep her window sits below an edge when perched. */
  sink: number;
  /** Her box width, so she isn't dropped half off a window. */
  charW: number;
  /** How far (px) a seat may be from her feet and still catch her. */
  reach: number;
}

function covers(r: { x: number; y: number; w: number; h: number }, x: number, y: number): boolean {
  return x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
}

/**
 * The seat nearest to where she was dropped: a window's top edge, a desktop
 * icon or a taskbar button. `windows` must be topmost first. Null = nothing
 * within reach, so she falls.
 */
export function dropSpot(drop: Drop, windows: WinRect[], perches: Perch[], area: Area): Spot | null {
  let best: Spot | null = null;
  let bestDist = Infinity;
  const consider = (ledge: Ledge, cx: number) => {
    const dist = Math.hypot(cx - drop.cx, ledge.top - drop.feet);
    if (dist > drop.reach || dist >= bestDist) return;
    bestDist = dist;
    best = { ledge, x: Math.round(cx - drop.winW / 2), y: Math.round(ledge.top - drop.winH + drop.sink) };
  };

  windows.forEach((r, i) => {
    // Somewhere along the top edge, under her if possible.
    const lo = r.x + Math.min(drop.charW / 2, r.w / 2);
    const hi = r.x + r.w - Math.min(drop.charW / 2, r.w / 2);
    const cx = Math.min(hi, Math.max(lo, drop.cx));
    // The edge right there must be visible (not under a window above it).
    if (windows.slice(0, i).some((w) => covers(w, cx, r.y + 1))) return;
    if (r.y < area.y - 1 || r.y > area.y + area.h) return;
    consider({ id: r.id, top: r.y, left: r.x, right: r.x + r.w }, cx);
  });

  for (const p of perches) {
    if (p.kind === "icon" && iconCovered(p, windows)) continue;
    const top = perchTop(p);
    consider(
      { id: -1, top, left: p.x, right: p.x + p.w, kind: p.kind, rect: { x: p.x, y: p.y, w: p.w, h: p.h } },
      p.x + p.w / 2,
    );
  }
  return best;
}
