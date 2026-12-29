/**
 * Behaviour states, named after the pose sheets:
 * idle (Black Cat standing), walk, perch, sit (hugging knees),
 * laydown, sleep, dance, music (headphones + phone),
 * plus the physics states grabbed (cursor grab), fall, and jump (hopping
 * up onto another window's top edge), and enter/exit (stepping out of / into
 * a door when she appears or is hidden).
 */
export type CharState =
  | "idle"
  | "walk"
  | "sit"
  | "perch"
  | "laydown"
  | "sleep"
  | "dance"
  | "music"
  | "talk"
  | "grabbed"
  | "fall"
  | "jump"
  | "enter"
  | "exit";

/** Door scenes from the drawn art (must match art-enter / s-exit in App.css). */
export const ENTER_MS = 2600;
export const EXIT_MS = 2200;

/**
 * How long (seconds) a state lasts before picking another one. Calm on
 * purpose: she settles into a pose for a while and only walks in short bursts.
 */
export const DURATION: Record<CharState, [min: number, max: number]> = {
  idle: [20, 45],
  walk: [2, 4],
  sit: [45, 120],
  perch: [45, 120],
  laydown: [60, 150],
  sleep: [120, 300],
  dance: [8, 14],
  music: [40, 90],
  talk: [2, 4], // set while a reply streams in; only times out if left over

  grabbed: [Infinity, Infinity],
  fall: [Infinity, Infinity],
  jump: [Infinity, Infinity],
  enter: [ENTER_MS / 1000, ENTER_MS / 1000],
  exit: [Infinity, Infinity],
};

export function durationOf(state: CharState): number {
  const [min, max] = DURATION[state];
  // Fixed lengths (incl. Infinity: Infinity - Infinity would be NaN).
  if (min === max) return min * 1000;
  return (min + Math.random() * (max - min)) * 1000;
}

/** Pick the next autonomous state. More likely to sleep late at night. */
export function pickNext(current: CharState, hour: number): CharState {
  const night = hour >= 23 || hour < 6;
  const weights: Partial<Record<CharState, number>> = {
    idle: 3,
    walk: 1,
    sit: 3,
    perch: 1.5,
    laydown: night ? 3 : 1.5,
    sleep: night ? 5 : 0.5,
    dance: night ? 0.1 : 0.3,
    music: 0.8,
  };
  // Waking up always goes through idle.
  if (current === "sleep") return "idle";
  // Never two walks in a row: after a short stroll she settles down.
  delete weights[current];

  const entries = Object.entries(weights) as [CharState, number][];
  let r = Math.random() * entries.reduce((sum, [, w]) => sum + w, 0);
  for (const [state, w] of entries) {
    r -= w;
    if (r <= 0) return state;
  }
  return "idle";
}
