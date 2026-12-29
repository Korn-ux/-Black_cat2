import { voice } from "../voice/voice";
import "./char-menu.css";

interface Props {
  open: boolean;
  chatOpen: boolean;
  onChat: () => void;
  onSettings: () => void;
  inCall: boolean;
  onCall: () => void;
  /** Pointer is over the menu (keeps it from closing). */
  onHover: (inside: boolean) => void;
}

const ICONS = {
  chat: (
    <>
      <path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-4.5 4v-4h0A2.5 2.5 0 0 1 4 13.5z" />
      <path d="M8.5 9.5h7M8.5 12.5h4" />
    </>
  ),
  close: <path d="M7 7l10 10M17 7L7 17" />,
  mic: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21" />
    </>
  ),
  phone: <path d="M6.6 4.5l2.6-.4 1.6 3.9-1.9 1.4a11 11 0 0 0 5.7 5.7l1.4-1.9 3.9 1.6-.4 2.6a2 2 0 0 1-2.1 1.7A15.6 15.6 0 0 1 4.9 6.6a2 2 0 0 1 1.7-2.1z" />,
  gear: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 2.5v3M12 18.5v3M21.5 12h-3M5.5 12h-3M18.7 5.3l-2.1 2.1M7.4 16.6l-2.1 2.1M18.7 18.7l-2.1-2.1M7.4 7.4L5.3 5.3" />
    </>
  ),
};

function Glyph({ name }: { name: keyof typeof ICONS }) {
  return (
    <svg viewBox="0 0 24 24" width={18} height={18} fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {ICONS[name]}
    </svg>
  );
}

/** Round buttons that pop out beside her: chat, hold-to-talk, settings. */
export function CharMenu({ open, chatOpen, onChat, onSettings, inCall, onCall, onHover }: Props) {
  return (
    <div
      className={`char-menu ${open ? "open" : ""}`}
      data-hit={open ? true : undefined}
      onPointerEnter={() => onHover(true)}
      onPointerLeave={() => onHover(false)}
      aria-hidden={!open}
    >
      <button
        type="button"
        className={chatOpen ? "on" : ""}
        onClick={onChat}
        tabIndex={open ? 0 : -1}
        aria-label={chatOpen ? "ປິດກ່ອງລົມ" : "ລົມກັບ Black Cat"}
        title={chatOpen ? "ປິດກ່ອງລົມ" : "ລົມກັບ Black Cat"}
      >
        <Glyph name={chatOpen ? "close" : "chat"} />
      </button>
      <button
        type="button"
        tabIndex={open ? 0 : -1}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          voice.pttStart();
        }}
        onPointerUp={() => voice.pttStop()}
        onPointerCancel={() => voice.pttStop()}
        aria-label="ກົດຄ້າງໄວ້ເພື່ອເວົ້າ"
        title="ກົດຄ້າງໄວ້ເພື່ອເວົ້າ"
      >
        <Glyph name="mic" />
      </button>
      <button
        type="button"
        className={inCall ? "on" : ""}
        onClick={onCall}
        tabIndex={open ? 0 : -1}
        aria-label={inCall ? "ວາງສາຍ" : "ໂທຫາ Black Cat"}
        title={inCall ? "ວາງສາຍ" : "ໂທຫາ (ລົມດ້ວຍສຽງ ບໍ່ຕ້ອງກົດປຸ່ມ)"}
      >
        <Glyph name="phone" />
      </button>
      <button type="button" onClick={onSettings} tabIndex={open ? 0 : -1} aria-label="ການຕັ້ງຄ່າ" title="ການຕັ້ງຄ່າ">
        <Glyph name="gear" />
      </button>
    </div>
  );
}
