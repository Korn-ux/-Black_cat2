import { useEffect, useRef } from "react";
import { tools, type Ask } from "./tools";
import { Glyph } from "../chat/glyphs";
import "./approval.css";

/** Allow / Deny for one tool call, or for a whole screen task (plan_task).
 *  Enter = Allow is deliberately not bound.
 *  `docked`: with the chat open it sits on her right. */
export function ApprovalCard({ ask, docked = false }: { ask: Ask; docked?: boolean }) {
  const denyRef = useRef<HTMLButtonElement>(null);
  const danger = ask.level === "danger" || !!ask.warning;
  const plan = ask.tool === "plan_task";

  // Focus Deny so a stray Enter/Space never approves.
  useEffect(() => denyRef.current?.focus(), [ask.id]);

  const title = plan ? "ຂໍເຮັດວຽກນີ້" : danger ? "ຂໍເຮັດສິ່ງທີ່ມີຄວາມສ່ຽງ" : "ຂໍອະນຸຍາດ";
  const warnings = [ask.warning, ask.level === "danger" ? "ກວດໃຫ້ແນ່ໃຈກ່ອນ: ອັນນີ້ອາດຍົກເລີກບໍ່ໄດ້" : null].filter(
    (w): w is string => !!w,
  );

  return (
    <div
      className={`approval ${docked ? "docked" : ""} ${danger ? "danger" : ""}`}
      data-hit
      role="alertdialog"
      aria-labelledby={`ask-${ask.id}`}
    >
      <header className="approval-head">
        <span className="approval-icon">
          <Glyph name={danger ? "warn" : "shield"} size={16} />
        </span>
        <span id={`ask-${ask.id}`} className="approval-title">
          {title}
        </span>
        {!plan && ask.label && <span className="approval-tool">{ask.label}</span>}
      </header>

      <p className="approval-what">{plan ? String(ask.args.goal ?? ask.summary) : ask.summary}</p>

      {plan && ask.steps.length > 0 && (
        <ol className="approval-steps">
          {ask.steps.map((s, i) => (
            <li key={i}>
              <span className="approval-num">{i + 1}</span>
              <span>{s}</span>
            </li>
          ))}
        </ol>
      )}

      {warnings.map((w) => (
        <p key={w} className="approval-warn">
          <Glyph name="warn" size={13} />
          <span>{w}</span>
        </p>
      ))}

      {plan && <p className="approval-note">ເຮັດຕາມແຜນນີ້ໂດຍບໍ່ຖາມອີກ, ຍົກເວັ້ນປຸ່ມສົ່ງ, ຈ່າຍ, ລຶບ. ກົດ Esc ເພື່ອຢຸດໄດ້ທຸກເວລາ.</p>}

      <div className="approval-actions">
        <button ref={denyRef} type="button" className="deny" onClick={() => tools.answer(ask.id, false)}>
          ບໍ່ອະນຸຍາດ
        </button>
        <button type="button" className="allow" onClick={() => tools.answer(ask.id, true)}>
          {plan ? "ອະນຸຍາດວຽກນີ້" : "ອະນຸຍາດ"}
        </button>
      </div>
      {ask.session_ok && (
        <button
          type="button"
          className="approval-session"
          onClick={() => tools.answer(ask.id, true, true)}
          title="ອ່ານໄດ້ໂດຍບໍ່ຖາມອີກ ຈົນກວ່າຈະປິດແອັບ ຫຼື ກົດ Ctrl+Alt+P"
        >
          ອະນຸຍາດຈົນປິດແອັບ
        </button>
      )}
    </div>
  );
}
