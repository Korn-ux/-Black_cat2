import { voice, type CallState } from "./voice";
import "./call-bar.css";

const TEXT: Record<Exclude<CallState, "off">, string> = {
  listening: "ກຳລັງຟັງ… ເວົ້າໄດ້ເລີຍ",
  hearing: "ໄດ້ຍິນຢູ່…",
  busy: "Black Cat ກຳລັງຕອບ",
};

/** Shown during a hands-free call: what she's doing, and hang up. */
export function CallBar({ state }: { state: Exclude<CallState, "off"> }) {
  return (
    <div className={`call-bar ${state}`} data-hit role="status" aria-live="polite">
      <span className="call-dot" aria-hidden />
      <span className="call-text">{TEXT[state]}</span>
      <button type="button" className="call-hang" onClick={() => voice.callStop()} aria-label="ວາງສາຍ" title="ວາງສາຍ">
        <svg viewBox="0 0 24 24" width={16} height={16} fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M3.5 14.5c4.7-4 12.3-4 17 0l-1.6 2.6-3.6-1.3v-2.4a10 10 0 0 0-6.6 0v2.4l-3.6 1.3z" />
        </svg>
        ວາງສາຍ
      </button>
    </div>
  );
}
