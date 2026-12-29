import { useEffect, useRef, useState } from "react";
import { CharMenu } from "./CharMenu";
import "./cues.css";
import { ENTER_ART, sprites } from "./sprites";
import type { CharState } from "./states";

interface Props {
  state: CharState;
  facing: 1 | -1;
  chip: boolean;
  /** Size multiplier from the character settings. */
  scale: number;
  /** Voice loudness says the mouth is open right now (talk state only). */
  mouthOpen: boolean;
  /** Push-to-talk is held, or a call hears speech. */
  listening: boolean;
  /** A message was sent and the reply hasn't started yet. */
  thinking?: boolean;
  /** She is taking a screenshot (looking at the screen). */
  looking: boolean;
  handlers: React.HTMLAttributes<HTMLDivElement>;
  chatOpen: boolean;
  onChat: () => void;
  onSettings: () => void;
  /** Music notes float around her (listening on the player). */
  notes?: boolean;
  /** Right-click on her, at window CSS px. */
  onMenu?: (x: number, y: number) => void;
  inCall: boolean;
  onCall: () => void;
}

/** The side menu closes this long after the pointer leaves her and it. */
const MENU_LINGER_MS = 1500;
/** Movement below this (CSS px) between press and release counts as a click. */
const TAP_SLOP = 4;

/** Sunglasses width on her face (CSS px). */
const SHADES_W = 20;

export function Character(props: Props) {
  const { state, facing, chip, scale, mouthOpen, listening, looking, handlers, chatOpen, onChat, onSettings } = props;
  const poses = sprites[state];
  const [variant, setVariant] = useState(0);
  const [frame, setFrame] = useState(0);

  // A new pick among the state's poses each time she enters it.
  useEffect(() => {
    setVariant(poses.length > 1 ? Math.floor(Math.random() * poses.length) : 0);
  }, [state, poses]);

  const pose = poses[variant] ?? poses[0];
  // Disabled for the Black Cat walk pose: the CSS stride clip-path was tuned
  // for a tall upright figure and would slice the cat horizontally.
  const stride = false;

  useEffect(() => {
    setFrame(0);
    if (pose.frames.length < 2 || pose.lipSync) return;
    const id = window.setInterval(() => setFrame((f) => (f + 1) % pose.frames.length), 1000 / (pose.fps ?? 8));
    return () => window.clearInterval(id);
  }, [pose]);

  // Side menu: opens on hover or a single click on her; closes a moment
  // after the pointer has left both her and the menu.
  const [menuOpen, setMenuOpen] = useState(false);
  const inside = useRef({ char: false, menu: false });
  const lastSeen = useRef(0);
  const press = useRef<{ x: number; y: number } | null>(null);
  const busy = state === "grabbed" || state === "fall" || state === "jump" || state === "exit";

  useEffect(() => {
    if (busy) setMenuOpen(false);
  }, [busy]);

  useEffect(() => {
    if (!menuOpen) return;
    const id = window.setInterval(() => {
      const idle = performance.now() - lastSeen.current;
      const over = inside.current.char || inside.current.menu;
      // A click-through window may miss the pointer leaving: don't trust "over" forever.
      if ((!over && idle > MENU_LINGER_MS) || (!inside.current.menu && idle > 6000)) setMenuOpen(false);
    }, 250);
    return () => window.clearInterval(id);
  }, [menuOpen]);

  const seen = () => (lastSeen.current = performance.now());
  const openMenu = () => {
    seen();
    if (!busy) setMenuOpen(true);
  };

  // Just past her body, but never past the window's right edge (window is
  // 300px wide and she stands in its middle; the buttons are 36px).
  const menuOffset = Math.min(Math.round((pose.w / 2) * scale + 12), 300 / 2 - 44);
  const menuLeft = `calc(50% + ${menuOffset}px)`;

  return (
    <div className="char-wrap">
    <div
      className={`char state-${state}`}
      style={{ transform: scale === 1 ? undefined : `scale(${scale})`, transformOrigin: "50% 100%" }}
      // Only her opaque pixels catch the mouse (the sprite's data-alpha, see useClickThrough).
      {...handlers}
      onPointerEnter={() => {
        inside.current.char = true;
        openMenu();
      }}
      onPointerMove={(e) => {
        seen();
        handlers.onPointerMove?.(e);
      }}
      onPointerLeave={() => {
        inside.current.char = false;
        seen();
      }}
      onPointerDown={(e) => {
        press.current = { x: e.clientX, y: e.clientY };
        handlers.onPointerDown?.(e);
      }}
      onContextMenu={(e) => {
        // Right-click: her menu.
        e.preventDefault();
        setMenuOpen(false);
        props.onMenu?.(e.clientX, e.clientY);
      }}
      onClick={(e) => {
        const p = press.current;
        if (p && Math.hypot(e.clientX - p.x, e.clientY - p.y) < TAP_SLOP) {
          seen();
          setMenuOpen(!busy);
        }
      }}
    >
      {/* Door scenes are drawn as they should face: never mirrored. */}
      <div className="flip" style={{ transform: `scaleX(${state === "enter" || state === "exit" ? 1 : facing})` }}>
        <div className="pose" style={{ width: pose.w, height: pose.h }}>
            {props.notes && <MusicNotes />}
            {state === "enter" && (
              <img
                className="door-art"
                src={ENTER_ART.src}
                alt=""
                draggable={false}
                style={{ left: ENTER_ART.left, width: ENTER_ART.w, height: ENTER_ART.h }}
              />
            )}
            {stride && (
              <div className="stride" aria-hidden>
                <img className="leg leg-b" src={pose.frames[0]} alt="" draggable={false} />
                <img className="leg leg-a" src={pose.frames[0]} alt="" draggable={false} />
                <img className="body" src={pose.frames[0]} alt="" draggable={false} />
              </div>
            )}
            <img
              className={stride ? "sprite hit-only" : "sprite"}
              src={pose.frames[pose.lipSync ? (mouthOpen ? 1 : 0) : frame]}
              width={pose.w}
              height={pose.h}
              alt=""
              draggable={false}
              data-hit
              data-alpha
            />
            {chip && pose.face && (
              <img
                className="shades"
                src="/sprites/shades.png"
                alt=""
                draggable={false}
                style={{
                  left: pose.face.x - SHADES_W * 0.4,
                  top: pose.face.y - SHADES_W * 0.15,
                  width: SHADES_W,
                  transform: pose.face.tilt ? `rotate(${pose.face.tilt}deg)` : undefined,
                }}
              />
            )}
          </div>
      </div>
      {listening && (
        <svg className="listen-waves" width="22" height="26" viewBox="0 0 22 26" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" role="status" aria-label="ກຳລັງຟັງ">
          <path d="M4 9.5a5 5 0 0 1 0 7" />
          <path d="M9 6a10 10 0 0 1 0 14" />
          <path d="M14 2.5a15 15 0 0 1 0 21" />
        </svg>
      )}
      {props.thinking && !listening && (
        <div className="think" role="status" aria-label="ກຳລັງຄິດ">
          <span />
          <span />
          <span />
        </div>
      )}
      {looking && (
        <div className="eye-badge" role="status" aria-label="Black Cat is looking at your screen">
          👁 ກຳລັງເບິ່ງໜ້າຈໍ
        </div>
      )}
    </div>
      <div style={{ ["--menu-left" as string]: menuLeft }} className="char-menu-anchor">
        <CharMenu
          open={menuOpen}
          chatOpen={chatOpen}
          onChat={() => {
            onChat();
            setMenuOpen(false);
          }}
          onSettings={() => {
            onSettings();
            setMenuOpen(false);
          }}
          inCall={props.inCall}
          onCall={() => {
            props.onCall();
            setMenuOpen(false);
          }}
          onHover={(over) => {
            inside.current.menu = over;
            seen();
          }}
        />
      </div>
    </div>
  );
}


/** Little notes floating around her head while she listens. */
function MusicNotes() {
  const note = (
    <svg viewBox="0 0 24 24" width={16} height={16} fill="currentColor" aria-hidden>
      <path d="M9 4.5l10-2v12a2.8 2.8 0 1 1-2-2.7V7L11 8.2v8.3a2.8 2.8 0 1 1-2-2.7z" />
    </svg>
  );
  return (
    <div className="music-notes">
      {note}
      {note}
      {note}
    </div>
  );
}
