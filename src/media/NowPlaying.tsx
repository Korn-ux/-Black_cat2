import { useEffect, useRef, useState } from "react";
import "@fontsource/ibm-plex-sans-condensed/500.css";
import "@fontsource/ibm-plex-sans-condensed/600.css";
import { formatTime, media, type MediaAction, type MediaInfo } from "./media";
import "./now-playing.css";

interface Props {
  info: MediaInfo;
  /** When `info` arrived (performance.now()), to advance the progress bar. */
  receivedAt: number;
  onClose: () => void;
  /** She's sitting on the card's left side: keep the title clear of her legs. */
  seated?: boolean;
}

const ICONS = {
  prev: (
    <g fill="currentColor" stroke="none">
      <rect x="5" y="5.5" width="2.6" height="13" rx="1" />
      <path d="M19 6v12l-9.5-6z" />
    </g>
  ),
  next: (
    <g fill="currentColor" stroke="none">
      <rect x="16.4" y="5.5" width="2.6" height="13" rx="1" />
      <path d="M5 6v12l9.5-6z" />
    </g>
  ),
  play: <path d="M8.5 5.5v13l10.5-6.5z" fill="currentColor" stroke="none" />,
  pause: <path d="M8.5 6v12M15.5 6v12" />,
  close: <path d="M7 7l10 10M17 7L7 17" />,
};

function Glyph({ name, size = 18 }: { name: keyof typeof ICONS; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth={2.4} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {ICONS[name]}
    </svg>
  );
}

/** Dark neon player card she sits on: title, artist, seek bar, prev / play-pause / next. */
export function NowPlaying({ info, receivedAt, onClose, seated }: Props) {
  const [now, setNow] = useState(() => performance.now());
  const [busy, setBusy] = useState<MediaAction | null>(null);
  /** Position under the finger while dragging the seek bar. */
  const [scrub, setScrub] = useState<number | null>(null);
  /** Seeked here; shown until the player reports the new position. */
  const pendingSeek = useRef<{ to: number; at: number } | null>(null);

  // Advance the bar locally between updates while playing.
  useEffect(() => {
    if (!info.playing) return;
    const id = window.setInterval(() => setNow(performance.now()), 500);
    return () => window.clearInterval(id);
  }, [info.playing]);

  let base = info.position;
  let since = receivedAt;
  const p = pendingSeek.current;
  if (p && p.at > receivedAt) {
    base = p.to;
    since = p.at;
  }
  const elapsed = info.playing ? (now - since) / 1000 : 0;
  const live = Math.min(info.duration || Infinity, base + Math.max(0, elapsed));
  const pos = scrub ?? live;
  const pct = info.duration > 0 ? Math.min(100, (pos / info.duration) * 100) : 0;

  async function act(a: MediaAction) {
    setBusy(a);
    try {
      await media.control(a);
    } catch {
      /* the player refused; the next poll shows the real state */
    } finally {
      setBusy(null);
    }
  }

  function commitSeek() {
    if (scrub == null) return;
    pendingSeek.current = { to: scrub, at: performance.now() };
    setNow(performance.now());
    media.seek(scrub).catch(() => {});
    setScrub(null);
  }

  return (
    <section className={seated ? "now-playing seated" : "now-playing"} data-hit aria-label="ກຳລັງຫຼິ້ນ">
      <div className="np-head">
        <div className="np-text">
          <div className="np-title" title={info.title}>
            {info.title}
          </div>
          <div className="np-artist" title={info.artist || info.app}>
            {info.artist || info.app}
          </div>
        </div>
        <button
          type="button"
          className="np-close"
          onClick={onClose}
          aria-label="ປິດແທັກຟັງເພງຈົນກວ່າຈະເປີດໃໝ່"
          title="ປິດແທັກຟັງເພງ (ເປີດຄືນໄດ້ໃນ Tray ຫຼື ຕັ້ງຄ່າ → ທົ່ວໄປ)"
        >
          <Glyph name="close" size={16} />
        </button>
      </div>

      {info.duration > 0 && (
        <input
          className="np-seek"
          type="range"
          min={0}
          max={info.duration}
          step={1}
          value={pos}
          disabled={!info.can_seek}
          style={{ ["--pct" as string]: `${pct}%` }}
          onChange={(e) => setScrub(Number(e.target.value))}
          onPointerUp={commitSeek}
          onKeyUp={commitSeek}
          onBlur={commitSeek}
          aria-label="ຕຳແໜ່ງເພງ"
          aria-valuetext={`${formatTime(pos)} / ${formatTime(info.duration)}`}
        />
      )}

      <div className="np-controls">
        <button type="button" onClick={() => act("previous")} disabled={!info.can_prev || !!busy} aria-label="ເພງກ່ອນ">
          <Glyph name="prev" />
        </button>
        <button
          type="button"
          className="np-play"
          onClick={() => act("play_pause")}
          disabled={!info.can_play_pause || !!busy}
          aria-label={info.playing ? "ຢຸດຊົ່ວຄາວ" : "ຫຼິ້ນ"}
        >
          <Glyph name={info.playing ? "pause" : "play"} size={20} />
        </button>
        <button type="button" onClick={() => act("next")} disabled={!info.can_next || !!busy} aria-label="ເພງຕໍ່ໄປ">
          <Glyph name="next" />
        </button>
        {info.duration > 0 && (
          <span className="np-time">
            {formatTime(pos)} / {formatTime(info.duration)}
          </span>
        )}
      </div>
    </section>
  );
}
