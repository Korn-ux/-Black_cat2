import { useEffect, useLayoutEffect, useRef, useState } from "react";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "./context-menu.css";

export type MenuAction =
  | "settings"
  | "call"
  | "chat"
  | "quiet"
  | "dance"
  | "music"
  | "sleep"
  | "wake"
  | "stop"
  | "hide"
  | "quit";

interface Props {
  /** Where it was opened (window CSS px). */
  at: { x: number; y: number };
  quiet: boolean;
  inCall: boolean;
  onAction: (a: MenuAction) => void;
  onClose: () => void;
}

const ICONS: Record<string, React.ReactNode> = {
  call: <path d="M6.6 4.5l2.6-.4 1.6 3.9-1.9 1.4a11 11 0 0 0 5.7 5.7l1.4-1.9 3.9 1.6-.4 2.6a2 2 0 0 1-2.1 1.7A15.6 15.6 0 0 1 4.9 6.6a2 2 0 0 1 1.7-2.1z" />,
  settings: (
    <>
      <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="10" cy="17" r="2" />
    </>
  ),
  chat: <path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-4.5 4v-4A2.5 2.5 0 0 1 4 13.5z" />,
  quiet: (
    <>
      <path d="M4 9.5h3.5L12 6v12l-4.5-3.5H4z" />
      <path d="M16 9.5l4 5M20 9.5l-4 5" />
    </>
  ),
  stop: <rect x="6" y="6" width="12" height="12" rx="2" />,
  hide: (
    <>
      <path d="M5 4h9l5 3v13H5z" />
      <path d="M12 12h.01" />
    </>
  ),
  quit: (
    <>
      <path d="M12 3v8" />
      <path d="M7 6.5a7 7 0 1 0 10 0" />
    </>
  ),
  dance: (
    <>
      <circle cx="12" cy="5" r="2" />
      <path d="M12 7v6l-4 7M12 13l4 7M8 10l4-1 4 3" />
    </>
  ),
  music: (
    <>
      <path d="M9 17.5V6l10-2v11.5" />
      <circle cx="6.5" cy="17.5" r="2.5" />
      <circle cx="16.5" cy="15.5" r="2.5" />
    </>
  ),
  sleep: <path d="M19 14.5A8 8 0 0 1 9.5 5a8 8 0 1 0 9.5 9.5z" />,
  wake: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4" />
    </>
  ),
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
};

function Glyph({ name }: { name: string }) {
  return (
    <svg viewBox="0 0 24 24" width={16} height={16} fill="none" stroke="currentColor" strokeWidth={1.7} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {ICONS[name]}
    </svg>
  );
}

const POSES: { id: MenuAction; label: string }[] = [
  { id: "dance", label: "ເຕັ້ນ" },
  { id: "music", label: "ຟັງເພງ" },
  { id: "sleep", label: "ນອນ" },
  { id: "wake", label: "ຕື່ນ" },
];

/** Her right-click menu, styled like the settings window. */
export function ContextMenu({ at, quiet, inCall, onAction, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState(at);

  // Keep it inside the (small) window.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const m = 6;
    setPos({
      x: Math.max(m, Math.min(at.x, window.innerWidth - r.width - m)),
      y: Math.max(m, Math.min(at.y, window.innerHeight - r.height - m)),
    });
    el.focus(); // keyboard ready (arrows step into the items) without highlighting one
  }, [at]);

  // Close on Esc, a click elsewhere, or when the window loses focus.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        const items = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>("button") ?? []);
        const i = items.indexOf(document.activeElement as HTMLButtonElement);
        items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
        e.preventDefault();
      }
    };
    const down = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) onClose();
    };
    window.addEventListener("keydown", key);
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("blur", onClose);
    };
  }, [onClose]);

  const act = (a: MenuAction) => {
    onAction(a);
    onClose();
  };

  const item = (a: MenuAction, label: string, extra?: React.ReactNode) => (
    <button type="button" role="menuitem" className="cm-item" onClick={() => act(a)}>
      <Glyph name={a} />
      <span className="cm-label">{label}</span>
      {extra}
    </button>
  );

  return (
    <div ref={ref} className="ctx-menu" role="menu" aria-label="Black Cat" tabIndex={-1} data-hit style={{ left: pos.x, top: pos.y }} onContextMenu={(e) => e.preventDefault()}>
      <div className="cm-head">Black Cat</div>
      {item("chat", "ລົມ")}
      {item("call", inCall ? "ວາງສາຍ" : "ໂທຫາ Black Cat")}
      {item("settings", "ເປີດການຕັ້ງຄ່າ")}
      <button type="button" role="menuitemcheckbox" aria-checked={quiet} className="cm-item" onClick={() => act("quiet")}>
        <Glyph name="quiet" />
        <span className="cm-label">ໂໝດງຽບ</span>
        <span className={quiet ? "cm-switch on" : "cm-switch"} aria-hidden />
      </button>

      <div className="cm-sep" />
      <div className="cm-group-label">ທ່າທາງ</div>
      <div className="cm-poses" role="group" aria-label="ທ່າທາງ">
        {POSES.map((p) => (
          <button key={p.id} type="button" role="menuitem" className="cm-pose" onClick={() => act(p.id)} title={p.label}>
            <Glyph name={p.id} />
            <span>{p.label}</span>
          </button>
        ))}
      </div>

      <div className="cm-sep" />
      {item("stop", "ຢຸດທຸກຢ່າງ", <kbd>Ctrl+Alt+P</kbd>)}
      {item("hide", "ເຊື່ອງ Black Cat")}
      <div className="cm-sep" />
      {item("quit", "ອອກ")}
    </div>
  );
}
