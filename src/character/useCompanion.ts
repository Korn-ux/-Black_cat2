import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  currentMonitor,
  cursorPosition,
  getCurrentWindow,
  monitorFromPoint,
  primaryMonitor,
  PhysicalPosition,
  PhysicalSize,
  type Monitor,
} from "@tauri-apps/api/window";
import { durationOf, pickNext, type CharState } from "./states";
import { PERCH_HEADROOM, PERCH_SEAT } from "./sprites";
import {
  ledgeStillThere,
  listWindows,
  pickLedge,
  windowRect,
  type Area,
  type Ledge,
} from "../desktop/ledges";
import { choosePerch, listPerches, perchSpots, perchStillThere } from "../desktop/perches";
import { dropSpot } from "../desktop/drop";
import { cardRect, SEAT_X, type CardRect } from "../media/player";
import { BASE_H, BASE_W, chatSize, regrow, resizeHidden } from "../desktop/grow";

const GRAVITY = 2600; // logical px / s²
const WALK_SPEED = 55; // logical px / s
const DRAG_THRESHOLD = 4; // logical px before a press becomes a drag
const JUMP_SPEED = 900; // logical px / s, average along the hop
const LEDGE_CHECK_MS = 250; // how often to check the window she sits on
const PERCH_CHECK_MS = 1000; // icons/taskbar buttons: a slower (UI Automation) check
const PLAYER_FOLLOW_MS = 50; // on the music player: follow it as it's dragged
/** Let go this close (logical px) to an edge, icon or taskbar button and she sits on it. */
const DROP_REACH = 70;

/** Fallback character box (matches .char in App.css) if it can't be measured. */
const CHAR_W = 140;
const CHAR_H = 200;

interface Jump {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  t0: number;
  dur: number;
  arc: number;
  ledge: Ledge;
}

interface Brain {
  state: CharState;
  until: number;
  frozen: boolean;
  x: number;
  y: number;
  vy: number;
  dir: 1 | -1;
  area: Area | null;
  winW: number;
  winH: number;
  /** Her window's normal size (chat closed), physical px. */
  baseW: number;
  baseH: number;
  /** Chat open: the window is bigger (wanted even before setup finished). */
  wide: boolean;
  scale: number;
  grabOffset: { x: number; y: number };
  press: { x: number; y: number } | null;
  cursor: { x: number; y: number } | null;
  cursorBusy: boolean;
  /** Just let go: looking for somewhere to sit, so stop following the cursor. */
  dropping: boolean;
  moveBusy: boolean;
  lastSent: { x: number; y: number };
  /** The window edge she's sitting on, if any. */
  ledge: Ledge | null;
  jump: Jump | null;
  /** Just entered perch on the floor: look for a window edge to hop onto. */
  seekPending: boolean;
  ledgeCheckBusy: boolean;
  ledgeCheckAt: number;
}

function areaOf(m: Monitor | null): Area | null {
  if (!m) return null;
  const { position, size } = m.workArea;
  return { x: position.x, y: position.y, w: size.width, h: size.height };
}

/** The character's on-screen box in physical px. */
function charSize(): { w: number; h: number } {
  const dpr = window.devicePixelRatio;
  const el = document.querySelector(".char");
  const r = el?.getBoundingClientRect();
  return r && r.width > 0 ? { w: r.width * dpr, h: r.height * dpr } : { w: CHAR_W * dpr, h: CHAR_H * dpr };
}

/**
 * The companion's "brain": an autonomous state machine plus simple physics
 * that moves the whole (transparent) window around the desktop.
 * All coordinates are physical pixels.
 */
/**
 * `speed`: walking speed multiplier; `size`: drawing scale (both from the
 * character settings).
 */
export function useCompanion(speed = 1, size = 1, music = false) {
  /** Music is playing: whenever she'd pick something new, she sits and listens. */
  const musicRef = useRef(music);
  musicRef.current = music;
  const speedRef = useRef(speed);
  speedRef.current = speed;
  const sizeRef = useRef(size);
  sizeRef.current = size;
  /** Physical px her window sits below a window edge in this pose (perch: legs dangle). */
  const sinkFor = (state: CharState, scale: number) => (state === "perch" ? PERCH_SEAT * sizeRef.current * scale : 0);
  const [state, setState] = useState<CharState>("fall");
  const [facing, setFacing] = useState<1 | -1>(1);
  /** Sitting on a window edge, icon or taskbar button (not the floor). */
  const [onLedge, setOnLedge] = useState(false);
  /** What she's sitting on, if not the floor. */
  const [ledgeKind, setLedgeKind] = useState<Ledge["kind"] | null>(null);
  const b = useRef<Brain>({
    state: "fall",
    until: Infinity,
    frozen: false,
    x: 0,
    y: 0,
    vy: 0,
    dir: 1,
    area: null,
    winW: 0,
    winH: 0,
    baseW: 0,
    baseH: 0,
    wide: false,
    scale: 1,
    grabOffset: { x: 0, y: 0 },
    press: null,
    cursor: null,
    cursorBusy: false,
    dropping: false,
    moveBusy: false,
    lastSent: { x: NaN, y: NaN },
    ledge: null,
    jump: null,
    seekPending: false,
    ledgeCheckBusy: false,
    ledgeCheckAt: 0,
  });

  const enter = useCallback((next: CharState) => {
    const k = b.current;
    k.state = next;
    k.until = performance.now() + durationOf(next);
    if (next !== "jump") k.jump = null;
    if (next === "grabbed") k.ledge = null;
    if (next === "walk") {
      k.dir = Math.random() < 0.5 ? -1 : 1;
      setFacing(k.dir);
    }
    if (next === "fall") k.vy = 0;
    k.seekPending = next === "perch" && !k.ledge;
    setOnLedge(!!k.ledge);
    setLedgeKind(k.ledge ? (k.ledge.kind ?? "window") : null);
    setState(next);
  }, []);

  // Setup + main loop.
  useEffect(() => {
    const win = getCurrentWindow();
    let raf = 0;
    let alive = true;
    // The window starts hidden; if setup fails, show it anyway so she never goes missing.
    const showAnyway = window.setTimeout(() => void win.show().catch(() => {}), 3000);

    (async () => {
      // The window starts hidden, and a hidden window may not know its screen:
      // then use the main one, or she fell from the top of the screen.
      const [current, size, pos] = await Promise.all([currentMonitor(), win.outerSize(), win.outerPosition()]);
      const monitor = current ?? (await primaryMonitor().catch(() => null));
      const k = b.current;
      k.area = areaOf(monitor);
      k.scale = monitor?.scaleFactor ?? window.devicePixelRatio;
      // Her size from the config and the screen's scale (a hidden window's size can be stale).
      k.winW = k.baseW = monitor ? Math.round(BASE_W * k.scale) : size.width;
      k.winH = k.baseH = monitor ? Math.round(BASE_H * k.scale) : size.height;
      // Step out of a door on the floor, near the right edge.
      if (k.area) {
        k.x = k.area.x + k.area.w - k.winW - 80 * k.scale;
        k.y = k.area.y + k.area.h - k.winH;
        enter("enter");
      } else {
        k.x = pos.x;
        k.y = pos.y;
        enter("fall");
      }
      // The window starts hidden (tauri.conf.json): put it in her spot first,
      // then show it, so she doesn't flash up mid-screen and jump.
      k.lastSent = { x: k.x, y: k.y };
      await invoke("set_window_bounds", { x: k.x, y: k.y, w: k.winW, h: k.winH }).catch(() =>
        win.setPosition(new PhysicalPosition(k.x, k.y)).catch(() => {}),
      );
      await win.show().catch(() => {});
      window.clearTimeout(showAnyway);
      if (k.wide) setWide(true); // the chat opened before she was set up

      let last = performance.now();
      const tick = (now: number) => {
        if (!alive) return;
        const dt = Math.min(0.05, (now - last) / 1000);
        last = now;
        step(now, dt);
        raf = requestAnimationFrame(tick);
      };
      raf = requestAnimationFrame(tick);
    })();

    /** Look for a window edge near her and hop onto it. Stays on the floor if none. */
    const seekLedge = async () => {
      const k = b.current;
      if (!k.area) return;
      const c = charSize();
      const me = {
        x: k.x,
        y: k.y,
        winW: k.winW,
        winH: k.winH,
        charW: c.w,
        // Room needed above an edge = her height above the seat when perched.
        charH: Math.min(c.h, PERCH_HEADROOM * sizeRef.current * k.scale),
        sink: sinkFor("perch", k.scale),
      };
      const [windows, perches] = await Promise.all([listWindows(), listPerches()]);
      // A window edge, a desktop icon or a taskbar button.
      const spot = choosePerch(pickLedge(windows, me, k.area), perchSpots(perches, windows, me, k.area));
      // Things may have changed while we were asking.
      if (!spot || !alive || k.state !== "perch" || k.frozen || k.ledge) return;

      const dist = Math.hypot(spot.x - k.x, spot.y - k.y);
      enter("jump");
      k.jump = {
        x0: k.x,
        y0: k.y,
        x1: spot.x,
        y1: spot.y,
        t0: performance.now(),
        dur: Math.min(1.1, Math.max(0.45, dist / (JUMP_SPEED * k.scale))) * 1000,
        // Peak a bit above whichever end is higher.
        arc: Math.max(0, (k.y - spot.y) / 2) + 60 * k.scale,
        ledge: spot.ledge,
      };
      k.dir = spot.x >= k.x ? 1 : -1;
      setFacing(k.dir);
    };

    /**
     * Fall off if what she sits on changed: a window moved, resized, closed or
     * minimized; an icon moved or got covered; a taskbar button shifted.
     */
    const checkLedge = (now: number) => {
      const k = b.current;
      const ledge = k.ledge;
      if (!ledge || k.ledgeCheckBusy) return;
      const isWindow = !ledge.kind || ledge.kind === "window";
      if (ledge.kind === "player") {
        if (now - k.ledgeCheckAt < PLAYER_FOLLOW_MS) return;
        k.ledgeCheckBusy = true;
        k.ledgeCheckAt = now;
        // The player is her seat: when it's dragged she rides along; hidden = she falls.
        cardRect()
          .then((r) => {
            if (k.ledge !== ledge) return;
            if (!r) {
              k.ledge = null;
              return;
            }
            const old = ledge.rect;
            if (old && (r.x !== old.x || r.y !== old.y)) {
              k.x += r.x - old.x;
              ledge.top = r.y;
              ledge.left = r.x;
              ledge.right = r.x + r.w;
              ledge.rect = { x: r.x, y: r.y, w: r.w, h: 0 };
            }
          })
          .finally(() => (k.ledgeCheckBusy = false));
        return;
      }
      if (now - k.ledgeCheckAt < (isWindow ? LEDGE_CHECK_MS : PERCH_CHECK_MS)) return;
      k.ledgeCheckBusy = true;
      k.ledgeCheckAt = now;
      const still = isWindow
        ? windowRect(ledge.id).then((r) => ledgeStillThere(ledge, r))
        : Promise.all([listPerches(), listWindows()]).then(([p, w]) => perchStillThere(ledge, p, w));
      still
        .then((ok) => {
          if (k.ledge === ledge && !ok) k.ledge = null;
        })
        .finally(() => (k.ledgeCheckBusy = false));
    };

    const step = (now: number, dt: number) => {
      const k = b.current;
      if (!k.area) return;
      const floor = k.area.y + k.area.h - k.winH;
      const minX = k.area.x;
      const maxX = k.area.x + k.area.w - k.winW;

      switch (k.state) {
        case "grabbed": {
          if (!k.cursorBusy) {
            k.cursorBusy = true;
            cursorPosition()
              .then((c) => (k.cursor = { x: c.x, y: c.y }))
              .finally(() => (k.cursorBusy = false));
          }
          if (k.cursor && !k.dropping) {
            k.x = k.cursor.x - k.grabOffset.x;
            k.y = k.cursor.y - k.grabOffset.y;
          }
          break;
        }
        case "fall": {
          k.vy += GRAVITY * k.scale * dt;
          k.y += k.vy * dt;
          if (k.y >= floor) {
            k.y = floor;
            k.vy = 0;
            enter("idle");
          }
          break;
        }
        case "jump": {
          const j = k.jump;
          if (!j) {
            enter("fall");
            break;
          }
          const t = (now - j.t0) / j.dur;
          if (t >= 1) {
            k.x = j.x1;
            k.y = j.y1;
            k.ledge = j.ledge;
            k.ledgeCheckAt = 0; // check right away that it's still there
            enter("perch");
          } else {
            k.x = j.x0 + (j.x1 - j.x0) * t;
            k.y = j.y0 + (j.y1 - j.y0) * t - j.arc * 4 * t * (1 - t);
          }
          break;
        }
        default: {
          checkLedge(now);
          const ground = k.ledge ? k.ledge.top - k.winH + sinkFor(k.state, k.scale) : floor;
          // On the floor, being above it means it moved (taskbar, monitor change...).
          // On a ledge, a pose change only shifts how deep she sits.
          if (!k.ledge && k.y < ground - 1) {
            enter("fall");
            break;
          }
          k.y = ground;
          if (k.state === "walk") {
            k.x += k.dir * WALK_SPEED * speedRef.current * k.scale * dt;
            if (k.x <= minX || k.x >= maxX) {
              k.dir = k.dir === 1 ? -1 : 1;
              setFacing(k.dir);
            }
          }
          if (k.seekPending && !k.frozen) {
            k.seekPending = false;
            void seekLedge();
          }
          if (k.state === "enter" && now >= k.until) {
            // Through the door: back to her normal pose even when frozen
            // (quiet mode, chat open), or she'd keep the walking pose.
            enter("idle");
          } else if (!k.frozen && now >= k.until) {
            if (k.ledge?.kind === "player" && musicRef.current) {
              k.until = now + 60_000; // listening on the player: stay
            } else if (k.ledge) {
              k.ledge = null; // done sitting up there: hop down
              enter("fall");
            } else if (k.state !== "exit") {
              enter(musicRef.current ? "music" : pickNext(k.state, new Date().getHours()));
            }
          }
        }
      }
      if (k.state !== "grabbed") {
        // On an icon or button near the screen edge her (wide, transparent)
        // window may hang off screen, down to her middle.
        const slack = k.ledge?.kind && k.ledge.kind !== "window" ? k.winW / 2 : 0;
        k.x = Math.min(maxX + slack, Math.max(minX - slack, k.x));
      }

      const nx = Math.round(k.x);
      const ny = Math.round(k.y);
      if (!k.moveBusy && (nx !== k.lastSent.x || ny !== k.lastSent.y)) {
        k.moveBusy = true;
        k.lastSent = { x: nx, y: ny };
        win
          .setPosition(new PhysicalPosition(nx, ny))
          .finally(() => (k.moveBusy = false));
      }
    };

    return () => {
      alive = false;
      cancelAnimationFrame(raf);
      window.clearTimeout(showAnyway);
    };
  }, [enter]);

  // --- Mouse interaction: press, drag past threshold, release to fall. ---
  const onPointerDown = useCallback((e: React.PointerEvent) => {
    if (e.button !== 0) return;
    (e.target as Element).setPointerCapture(e.pointerId);
    b.current.press = { x: e.clientX, y: e.clientY };
  }, []);

  const onPointerMove = useCallback(
    (e: React.PointerEvent) => {
      const k = b.current;
      if (!k.press || k.state === "grabbed") return;
      if (Math.hypot(e.clientX - k.press.x, e.clientY - k.press.y) < DRAG_THRESHOLD) return;
      const dpr = window.devicePixelRatio;
      k.grabOffset = { x: k.press.x * dpr, y: k.press.y * dpr };
      k.cursor = null;
      enter("grabbed");
    },
    [enter],
  );

  const onPointerUp = useCallback(async () => {
    const k = b.current;
    k.press = null;
    if (k.state !== "grabbed" || k.dropping) return;
    k.dropping = true;
    /** Let go over the music player: sit on its left part (title stays clear). */
    const playerSpot = (card: CardRect | null) => {
      if (!card) return null;
      const reach = DROP_REACH * sizeRef.current * k.scale;
      const cx = k.x + k.winW / 2;
      const feet = k.y + k.winH;
      if (cx < card.x - reach || cx > card.x + card.w + reach || Math.abs(feet - card.y) > reach) return null;
      const seatCx = card.x + SEAT_X * k.scale;
      const ledge: Ledge = { id: -1, top: card.y, left: card.x, right: card.x + card.w, kind: "player", rect: { x: card.x, y: card.y, w: card.w, h: 0 } };
      return { ledge, x: Math.round(seatCx - k.winW / 2), y: Math.round(card.y - k.winH + sinkFor("perch", k.scale)) };
    };
    try {
      // Dropped on another monitor? Use that one's work area.
      const [m, windows, perches, card] = await Promise.all([
        monitorFromPoint(k.x + k.winW / 2, k.y + k.winH / 2),
        listWindows(),
        listPerches(),
        cardRect().catch(() => null),
      ]);
      if (m) {
        k.area = areaOf(m);
        k.scale = m.scaleFactor;
      }
      if (k.state !== "grabbed") return; // picked up again meanwhile
      // Let go over a window edge, an icon or a taskbar button: sit on it.
      const spot = playerSpot(card) ?? (k.area
        ? dropSpot(
            {
              cx: k.x + k.winW / 2,
              feet: k.y + k.winH,
              winW: k.winW,
              winH: k.winH,
              sink: sinkFor("perch", k.scale),
              charW: charSize().w,
              reach: DROP_REACH * sizeRef.current * k.scale,
            },
            windows,
            perches,
            k.area,
          )
        : null);
      if (spot) {
        k.x = spot.x;
        k.y = spot.y;
        k.ledge = spot.ledge;
        k.ledgeCheckAt = 0;
        enter("perch");
      } else {
        enter("fall");
      }
    } finally {
      k.dropping = false;
    }
  }, [enter]);

  /**
   * Force a state (e.g. from the tray menu or Claude). On a window edge she
   * stays up there and just changes pose; walking would leave the edge.
   */
  const force = useCallback(
    (next: CharState): boolean => {
      const k = b.current;
      if (k.state === "grabbed" || k.state === "fall" || k.state === "jump") return false;
      if (k.ledge && next === "walk") {
        k.ledge = null;
        enter("fall");
        return true;
      }
      enter(next);
      return true;
    },
    [enter],
  );

  /** Freeze autonomous behaviour (e.g. while chatting). */
  const setFrozen = useCallback(
    (frozen: boolean) => {
      const k = b.current;
      k.frozen = frozen;
      if (frozen && !["grabbed", "fall", "jump", "enter", "exit"].includes(k.state)) enter("idle");
      if (!frozen) k.until = performance.now() + 2000;
    },
    [enter],
  );

  const isGrabbed = useCallback(() => b.current.state === "grabbed", []);

  /**
   * Chat open: make her window bigger (room for a long reply and the two side
   * panes), feet in the same spot; closed: back to normal. The main loop
   * then keeps the bigger window on screen.
   */
  const setWide = useCallback((wide: boolean) => {
    const k = b.current;
    k.wide = wide;
    if (!k.area || !k.baseW) return;
    const base = { w: k.baseW, h: k.baseH };
    const to = wide ? chatSize(base, k.y + k.winH, k.area, k.scale) : base;
    if (to.w === k.winW && to.h === k.winH) return;
    const p = regrow(k.x, k.y, { w: k.winW, h: k.winH }, to);
    k.x = p.x;
    k.y = p.y;
    k.winW = to.w;
    k.winH = to.h;
    k.lastSent = { x: p.x, y: p.y };
    // One step (moving and resizing separately jumped), with the page hidden
    // until it is redrawn at the new size (see resizeHidden).
    const apply = () =>
      invoke("set_window_bounds", { x: p.x, y: p.y, w: to.w, h: to.h }).catch(() => {
        const win = getCurrentWindow();
        return win.setPosition(new PhysicalPosition(p.x, p.y)).then(() => win.setSize(new PhysicalSize(to.w, to.h)));
      });
    void resizeHidden(apply, to);
  }, []);

  return {
    state,
    onLedge,
    ledgeKind,
    facing,
    force,
    setFrozen,
    isGrabbed,
    setWide,
    handlers: { onPointerDown, onPointerMove, onPointerUp, onPointerCancel: onPointerUp },
  };
}
