import { tools } from "./tools";
import "../voice/call-bar.css";

/** Shown for as long as Black Cat works through an approved screen task. */
export function ControlBar() {
  return (
    <div className="call-bar control listening" data-hit role="status" aria-live="polite">
      <span className="call-dot" aria-hidden />
      <span className="call-text">Black Cat ກຳລັງຄວບຄຸມເຄື່ອງ · Esc ເພື່ອຢຸດ</span>
      <button type="button" className="call-hang" onClick={() => tools.stop()} aria-label="ຢຸດ" title="ຢຸດທຸກຢ່າງ (Ctrl+Alt+P)">
        ຢຸດ
      </button>
    </div>
  );
}
