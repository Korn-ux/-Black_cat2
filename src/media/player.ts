import { emitTo } from "@tauri-apps/api/event";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";

/** The player window's label in tauri.conf.json. */
export const PLAYER_LABEL = "player";
/** Transparent margin (CSS px) around the card inside its window, room for the glow. */
export const CARD_INSET = 10;
/** Card width (CSS px), matches .now-playing. */
export const CARD_W = 280;
/** Where along the card she sits (CSS px from its left edge): its left part,
 *  so the title starts right of her dangling legs. */
export const SEAT_X = 62;

/** The card's top edge on screen, physical px; null when the player is hidden. */
export interface CardRect {
  x: number;
  y: number;
  w: number;
}

let cached: WebviewWindow | null = null;

async function playerWindow(): Promise<WebviewWindow | null> {
  if (!cached) cached = await WebviewWindow.getByLabel(PLAYER_LABEL);
  return cached;
}

export async function cardRect(): Promise<CardRect | null> {
  const w = await playerWindow();
  if (!w || !(await w.isVisible().catch(() => false))) return null;
  const [pos, scale] = await Promise.all([w.outerPosition(), w.scaleFactor()]);
  return { x: pos.x + CARD_INSET * scale, y: pos.y + CARD_INSET * scale, w: CARD_W * scale };
}

/** Tell the player whether she's sitting on it (it makes room for her legs). */
export function tellSeated(seated: boolean) {
  emitTo(PLAYER_LABEL, "blackcat-seated", seated).catch(() => {});
}
