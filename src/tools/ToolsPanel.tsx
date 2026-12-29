import { useEffect, useState } from "react";
import { LEVEL_LABEL, MODE_LABEL, tools, type LogEntry, type Mode, type ToolView } from "./tools";

interface Props {
  /** Omitted when embedded in the settings window. */
  onClose?: () => void;
}

const DECISION: Record<LogEntry["decision"], string> = {
  auto: "ເຮັດເລີຍ",
  allowed: "ອະນຸຍາດ",
  session: "ອະນຸຍາດແລ້ວ (ຈົນປິດແອັບ)",
  task: "ໃນວຽກທີ່ອະນຸຍາດແລ້ວ",
  denied: "ບໍ່ອະນຸຍາດ",
  stopped: "ຢຸດ",
  disabled: "ປິດຢູ່",
  invalid: "ຂໍ້ມູນຜິດ",
};

export function ToolsPanel({ onClose }: Props) {
  const [list, setList] = useState<ToolView[]>([]);
  const [log, setLog] = useState<LogEntry[]>([]);
  const [status, setStatus] = useState<string | null>(null);
  const [tab, setTab] = useState<"perms" | "log">("perms");

  useEffect(() => {
    tools.list().then(setList);
    tools.recentLog().then(setLog);
  }, []);

  function setMode(name: string, mode: Mode) {
    setList((l) => l.map((t) => (t.name === name ? { ...t, mode } : t)));
  }

  /** Whole level on (each tool's usual mode) or off. */
  function setLevel(level: ToolView["level"], on: boolean) {
    setList((l) =>
      l.map((t) => (t.level === level ? { ...t, mode: on ? (level === "safe" ? "auto" : "ask") : "off" } : t)),
    );
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    try {
      await tools.save(Object.fromEntries(list.map((t) => [t.name, t.mode])));
      setStatus("ບັນທຶກແລ້ວ ✓");
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  return (
    <form className="settings" data-hit onSubmit={save} onKeyDown={(e) => e.key === "Escape" && onClose?.()}>
      <div className="settings-head">
        <strong>ສິດ (tool)</strong>
        {onClose && (
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close tools">
            ×
          </button>
        )}
      </div>

      <div className="tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "perms"} onClick={() => setTab("perms")}>
          ສິດ
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === "log"}
          onClick={() => {
            setTab("log");
            tools.recentLog().then(setLog);
          }}
        >
          ບັນທຶກ
        </button>
      </div>

      {tab === "perms" ? (
        <>
          <div className="muted">ກົດ Ctrl+Alt+P (ຫຼື Esc ຕອນລາວກຳລັງເຮັດວຽກ) ເພື່ອຢຸດທຸກຢ່າງທັນທີ</div>
          {(["safe", "ask", "danger"] as const).map((level) => (
            <fieldset key={level} className={`tool-group ${level}`}>
              <legend>
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={list.some((t) => t.level === level && t.mode !== "off")}
                    onChange={(e) => setLevel(level, e.target.checked)}
                  />
                  {LEVEL_LABEL[level]}
                </label>
              </legend>
              {list
                .filter((t) => t.level === level)
                .map((t) => (
                  <label key={t.name} className="tool-row">
                    <span>{t.label}</span>
                    <select value={t.mode} onChange={(e) => setMode(t.name, e.target.value as Mode)}>
                      {t.choices.map((m) => (
                        <option key={m} value={m}>
                          {MODE_LABEL[m]}
                        </option>
                      ))}
                    </select>
                  </label>
                ))}
              {level === "danger" && <div className="muted">ເປີດແລ້ວ ກໍຍັງຖາມທຸກຄັ້ງ</div>}
            </fieldset>
          ))}
          {status && <div className="status">{status}</div>}
          <div className="row">
            <span />
            <button type="submit" className="primary">
              ບັນທຶກ
            </button>
          </div>
        </>
      ) : (
        <>
          {log.length === 0 && <div className="muted">ຍັງບໍ່ມີ</div>}
          <ul className="tool-log">
            {log.map((e, i) => (
              <li key={i} className={e.ok === false || e.decision === "denied" ? "bad" : ""}>
                <span className="when">{new Date(e.time * 1000).toLocaleString("en-GB", { dateStyle: "short", timeStyle: "short" })}</span>
                <span>
                  {e.tool} · {DECISION[e.decision] ?? e.decision}
                  {e.ok === false ? " · ຜິດພາດ" : ""}
                </span>
              </li>
            ))}
          </ul>
          <div className="row">
            <button type="button" className="text-btn" onClick={() => tools.openLog()}>
              ເປີດໄຟລ໌ log ເຕັມ
            </button>
            <span />
          </div>
        </>
      )}
    </form>
  );
}
