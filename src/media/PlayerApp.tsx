import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { currentMonitor, getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import { useNowPlaying } from "./media";
import { NowPlaying } from "./NowPlaying";
import { appSettings, type Appearance } from "../settings/api";
import "../App.css";
import "./player-window.css";

const POS_KEY = "black-cat.player-pos";

function savedPos(): { x: number; y: number } | null {
  try {
    const v = JSON.parse(localStorage.getItem(POS_KEY) ?? "null");
    return v && Number.isFinite(v.x) && Number.isFinite(v.y) ? v : null;
  } catch {
    return null;
  }
}

/**
 * The music player as its own small window: shown while something plays,
 * dragged anywhere by its background, and remembers where it was put.
 */
export function PlayerApp() {
  const { info, receivedAt } = useNowPlaying();
  /** Persistent preference: once turned off via × (or Settings/Tray), stays off until turned back on. */
  const [showPlayer, setShowPlayer] = useState(true);
  const [seated, setSeated] = useState(false);
  const placed = useRef(false);
  const visible = showPlayer && !!info;

  useEffect(() => {
    document.documentElement.classList.add("player-window");
    appSettings
      .appearance()
      .then((a) => setShowPlayer(a.show_player))
      .catch(() => {});
    const offSeated = listen<boolean>("blackcat-seated", (e) => setSeated(e.payload));
    const offLook = listen<Appearance>("appearance-changed", (e) => setShowPlayer(e.payload.show_player));
    return () => {
      offSeated.then((f) => f());
      offLook.then((f) => f());
    };
  }, []);

  // Show / hide the window with the track; place it the first time.
  useEffect(() => {
    const win = getCurrentWindow();
    if (!visible) {
      win.hide();
      return;
    }
    (async () => {
      if (!placed.current) {
        placed.current = true;
        const pos = savedPos();
        if (pos) {
          await win.setPosition(new PhysicalPosition(pos.x, pos.y));
        } else {
          // Bottom-right, above the taskbar, left of where she usually stands.
          const m = await currentMonitor();
          const size = await win.outerSize();
          if (m) {
            const { position, size: wa } = m.workArea;
            await win.setPosition(
              new PhysicalPosition(position.x + wa.width - size.width - Math.round(420 * m.scaleFactor), position.y + wa.height - size.height),
            );
          }
        }
      }
      await win.show();
    })();
  }, [visible]);

  // Remember where it was dragged to.
  useEffect(() => {
    const off = getCurrentWindow().onMoved(({ payload }) => {
      try {
        localStorage.setItem(POS_KEY, JSON.stringify({ x: payload.x, y: payload.y }));
      } catch {
        /* storage unavailable: it just won't remember */
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  /** Drag the window from anywhere on the card except its controls. */
  function onPointerDown(e: React.PointerEvent) {
    if (e.button !== 0) return;
    if ((e.target as Element).closest("button, input")) return;
    getCurrentWindow().startDragging();
  }

  if (!visible || !info) return null;
  return (
    <main className="player-stage" onPointerDown={onPointerDown}>
      <NowPlaying
        info={info}
        receivedAt={receivedAt}
        onClose={() => {
          setShowPlayer(false);
          appSettings.setShowPlayer(false).catch(() => {});
        }}
        seated={seated}
      />
    </main>
  );
}
