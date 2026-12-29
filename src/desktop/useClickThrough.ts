import { useEffect } from "react";
import { cursorPosition, getCurrentWindow } from "@tauri-apps/api/window";

/** Alpha channel of each sprite image, cached by URL. */
const alphaCache = new Map<string, { w: number; h: number; data: Uint8ClampedArray } | null>();

function alphaMap(img: HTMLImageElement) {
  const key = img.currentSrc || img.src;
  if (alphaCache.has(key)) return alphaCache.get(key)!;
  if (!img.complete || img.naturalWidth === 0) return null;
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  ctx.drawImage(img, 0, 0);
  const rgba = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
  const data = new Uint8ClampedArray(canvas.width * canvas.height);
  for (let i = 0; i < data.length; i++) data[i] = rgba[i * 4 + 3];
  const map = { w: canvas.width, h: canvas.height, data };
  alphaCache.set(key, map);
  return map;
}

/** Is the sprite opaque at this window point? (Mirrored when she faces left.) */
function opaqueAt(img: HTMLImageElement, x: number, y: number): boolean {
  const map = alphaMap(img);
  if (!map) return true;
  const r = img.getBoundingClientRect();
  let u = (x - r.left) / r.width;
  const v = (y - r.top) / r.height;
  if (img.closest(".flip")?.getAttribute("style")?.includes("scaleX(-1)")) u = 1 - u;
  if (u < 0 || u >= 1 || v < 0 || v >= 1) return false;
  // Look at a small neighbourhood so thin lines are still easy to grab.
  const px = Math.floor(u * map.w);
  const py = Math.floor(v * map.h);
  const R = 3;
  for (let dy = -R; dy <= R; dy++) {
    for (let dx = -R; dx <= R; dx++) {
      const qx = px + dx;
      const qy = py + dy;
      if (qx >= 0 && qy >= 0 && qx < map.w && qy < map.h && map.data[qy * map.w + qx] > 40) return true;
    }
  }
  return false;
}

/**
 * Lets clicks pass through the transparent parts of the window.
 * Only elements marked with `data-hit` catch the mouse; images marked
 * `data-alpha` only where they're opaque.
 * Polls the cursor because an ignoring window receives no mouse events.
 */
export function useClickThrough(forceSolid: () => boolean) {
  useEffect(() => {
    const win = getCurrentWindow();
    let ignoring = false;
    let busy = false;

    const id = window.setInterval(async () => {
      if (busy) return;
      busy = true;
      try {
        let hit = forceSolid();
        if (!hit) {
          const [c, p] = await Promise.all([cursorPosition(), win.outerPosition()]);
          const dpr = window.devicePixelRatio;
          const x = (c.x - p.x) / dpr;
          const y = (c.y - p.y) / dpr;
          if (x >= 0 && y >= 0 && x < window.innerWidth && y < window.innerHeight) {
            const target = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-hit]");
            hit = !!target && (!(target instanceof HTMLImageElement) || !("alpha" in target.dataset) || opaqueAt(target, x, y));
          }
        }
        if (hit === ignoring) {
          ignoring = !hit;
          await win.setIgnoreCursorEvents(ignoring);
        }
      } finally {
        busy = false;
      }
    }, 50);

    return () => {
      window.clearInterval(id);
      win.setIgnoreCursorEvents(false);
    };
  }, [forceSolid]);
}
