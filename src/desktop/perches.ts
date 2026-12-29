import { invoke } from "@tauri-apps/api/core";
import type { Area, Ledge, Me, Spot, WinRect } from "./ledges";

/** A desktop icon or a taskbar program button, in physical pixels (from Rust). */
export interface Perch {
  kind: "icon" | "taskbar";
  key: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export function listPerches(): Promise<Perch[]> {
  return invoke<Perch[]>("list_perches").catch(() => []);
}

/**
 * Where she sits on it. A taskbar button is the full taskbar height, but its
 * icon is the middle half: sit on top of the icon, not the button's edge.
 */
export function perchTop(p: Perch): number {
  return p.kind === "taskbar" ? Math.round(p.y + p.h * 0.25) : p.y;
}

function overlaps(a: { x: number; y: number; w: number; h: number }, b: WinRect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

/** Desktop icons sit under every window: usable only while nothing covers them. */
export function iconCovered(p: Perch, windows: WinRect[]): boolean {
  return windows.some((w) => overlaps(p, w));
}

/**
 * Spots on icons and taskbar buttons, nearest first. Her window may hang off
 * the screen edge so she can sit on an icon in the first column: her middle
 * just has to be on screen.
 */
export function perchSpots(perches: Perch[], windows: WinRect[], me: Me, area: Area): Spot[] {
  const myCx = me.x + me.winW / 2;
  const myFeet = me.y + me.winH - me.sink;
  const spots: { spot: Spot; dist: number }[] = [];
  for (const p of perches) {
    const top = perchTop(p);
    const cx = p.x + p.w / 2;
    if (cx < area.x || cx > area.x + area.w) continue;
    if (p.kind === "icon") {
      if (iconCovered(p, windows)) continue;
      if (top - me.charH < area.y) continue; // no room above (top row)
    }
    const ledge: Ledge = { id: -1, top, left: p.x, right: p.x + p.w, kind: p.kind, rect: { x: p.x, y: p.y, w: p.w, h: p.h } };
    spots.push({
      spot: { ledge, x: Math.round(cx - me.winW / 2), y: Math.round(top - me.winH + me.sink) },
      dist: Math.hypot(cx - myCx, top - myFeet),
    });
  }
  return spots.sort((a, b) => a.dist - b.dist).map((s) => s.spot);
}

/** Still there, same place and size (and, for an icon, not covered by a window)? */
export function perchStillThere(ledge: Ledge, perches: Perch[], windows: WinRect[]): boolean {
  const r = ledge.rect;
  if (!r) return false;
  const p = perches.find((q) => q.kind === ledge.kind && q.x === r.x && q.y === r.y && q.w === r.w && q.h === r.h);
  return !!p && !(p.kind === "icon" && iconCovered(p, windows));
}

/**
 * Pick where to perch: a window edge, any visible desktop icon, or a taskbar
 * button, chosen at random among what's available.
 */
export function choosePerch(windowSpot: Spot | null, spots: Spot[], rand = Math.random): Spot | null {
  const of = (kind: Ledge["kind"]) => spots.filter((s) => s.ledge.kind === kind);
  const options: { spot: Spot; weight: number }[] = [];
  if (windowSpot) options.push({ spot: windowSpot, weight: 0.35 });
  const icons = of("icon");
  const bar = of("taskbar");
  if (icons.length) options.push({ spot: icons[Math.floor(rand() * icons.length)], weight: 0.45 });
  if (bar.length) options.push({ spot: bar[Math.floor(rand() * bar.length)], weight: 0.2 });
  if (!options.length) return null;
  let r = rand() * options.reduce((s, o) => s + o.weight, 0);
  for (const o of options) {
    r -= o.weight;
    if (r <= 0) return o.spot;
  }
  return options[options.length - 1].spot;
}
