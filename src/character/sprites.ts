import type { CharState } from "./states";

/**
 * Character artwork, one pose per state (public/sprites/*.png).
 *
 * Every image was trimmed and scaled with one shared scale (standing = 200 CSS
 * px tall) and saved at 2× for sharp rendering on scaled screens. `w`/`h` are
 * the display size in CSS px; the pose stands on the bottom-center of the box.
 * Poses face RIGHT; the app mirrors them when she walks left.
 *
 * Motion comes from CSS (App.css, ".state-<name> .sprite"). To add real
 * frame-by-frame animation later, list several images in `frames` with an
 * `fps`. For lip-sync, give `talk` two frames [mouth closed, mouth open] and
 * `lipSync: true`.
 */
export interface Pose {
  frames: string[];
  fps?: number;
  w: number;
  h: number;
  lipSync?: boolean;
  /** How far above the image bottom she sits (CSS px), for the perch pose. */
  seat?: number;
  /** Middle of her eyes (CSS px from the image's top-left), for the sunglasses. */
  face?: { x: number; y: number; tilt?: number };
}

const pose = (name: string, w: number, h: number, extra: Partial<Pose> = {}): Pose => ({
  frames: [`/sprites/${name}.png`],
  w,
  h,
  ...extra,
});

const IDLE = pose("idle", 111, 130);
/** Floating in the air: used while held by the cursor and while falling. */
const FLOAT = pose("fall", 121, 136);

/** Several poses for one state = one is picked at random each time. */
export const sprites: Record<CharState, Pose[]> = {
  idle: [IDLE],
  talk: [IDLE],
  walk: [pose("walk", 121, 124)],
  sit: [pose("sit", 79, 130)],
  perch: [pose("perch", 85, 182, { seat: 46 })],
  laydown: [pose("laydown-a", 148, 54), pose("laydown-b", 102, 82)],
  sleep: [pose("sleep", 103, 58)],
  dance: [pose("dance", 109, 166)],
  music: [pose("music", 93, 149)],
  grabbed: [FLOAT],
  fall: [FLOAT],
  jump: [FLOAT],
  // Door scenes. Enter transitions into idle; exit is the back view.
  enter: [IDLE],
  exit: [pose("exit", 90, 136)],
};

/**
 * Enter pose (enter.png, 102×136) laid over idle (111×130), bottoms aligned.
 * Centered horizontally over the idle box: (111 - 102) / 2 = 4.5.
 */
export const ENTER_ART = { src: "/sprites/enter.png", w: 102, h: 136, left: (111 - 102) / 2 };

/** Seat height of the perch pose, used to sink her window below the edge. */
export const PERCH_SEAT = sprites.perch[0].seat ?? 0;
/** How tall she is above her seat when perched (CSS px): the room she needs. */
export const PERCH_HEADROOM = sprites.perch[0].h - PERCH_SEAT;
