import type { Area } from "./ledges";

/** Her window with the chat open, in logical px: room for the two side panes. */
export const CHAT_W = 720;
/** Tallest the chat window gets (logical px); the bubble grows into it. */
export const CHAT_H = 820;

export interface Size {
  w: number;
  h: number;
}

/**
 * Window size (physical px) with the chat open: wide enough for the panes
 * (never wider than the screen), tall up to CHAT_H but not past the top of
 * the screen above her feet, and never smaller than her normal window.
 */
export function chatSize(base: Size, feetY: number, area: Area, scale: number): Size {
  const w = Math.max(base.w, Math.min(Math.round(CHAT_W * scale), area.w));
  const room = feetY - area.y;
  const h = Math.max(base.h, Math.min(Math.round(CHAT_H * scale), room));
  return { w, h };
}

/** New window position for a new size: her feet stay put, centred. */
export function regrow(x: number, y: number, from: Size, to: Size): { x: number; y: number } {
  return { x: Math.round(x + (from.w - to.w) / 2), y: y + from.h - to.h };
}

/** Her normal window in logical px (tauri.conf.json, main window). */
export const BASE_W = 300;
export const BASE_H = 440;

/** The page already has the size `to` (physical px), within a pixel or two. */
export function pageIs(to: Size, inner: Size, dpr: number): boolean {
  return Math.abs(Math.round(inner.w * dpr) - to.w) <= 2 && Math.abs(Math.round(inner.h * dpr) - to.h) <= 2;
}

const frame = () => new Promise<void>((r) => requestAnimationFrame(() => r()));

function pageResized(to: Size, ms: number): Promise<void> {
  return new Promise((done) => {
    const check = () => pageIs(to, { w: window.innerWidth, h: window.innerHeight }, window.devicePixelRatio);
    if (check()) return done();
    const finish = () => {
      window.removeEventListener("resize", onResize);
      window.clearTimeout(timer);
      done();
    };
    const onResize = () => check() && finish();
    const timer = window.setTimeout(finish, ms);
    window.addEventListener("resize", onResize);
  });
}

let hiding = 0;

/**
 * Resize her window with the page hidden meanwhile. Until WebView2 repaints,
 * Windows shows the old frame at the new window's top-left: measured, she
 * appeared 380 px higher for that frame when the chat opened. Hidden, that
 * frame is empty instead. (`.regrowing` in App.css.)
 */
export async function resizeHidden(apply: () => Promise<unknown>, to: Size): Promise<void> {
  const root = document.documentElement;
  hiding++;
  root.classList.add("regrowing");
  try {
    // Two frames: the hidden page is on screen before the window changes.
    await frame();
    await frame();
    await apply();
    await pageResized(to, 300);
    await frame();
    await frame();
  } finally {
    if (--hiding === 0) root.classList.remove("regrowing");
  }
}
