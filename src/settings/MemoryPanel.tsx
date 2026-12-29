import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { brain } from "../ai/brain";
import "./memory.css";

interface MemoryView {
  facts: string[];
  summary: string;
  messages: number;
  notes: { key: string; folder: string; count: number }[];
  notes_dir: string;
}

/** A button that needs a second click within a few seconds. */
function ConfirmButton({ label, confirm, onConfirm }: { label: string; confirm: string; onConfirm: () => void }) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  return (
    <button
      type="button"
      className={armed ? "danger-btn armed" : "danger-btn"}
      onClick={() => {
        if (armed) {
          setArmed(false);
          onConfirm();
        } else {
          setArmed(true);
          timer.current = window.setTimeout(() => setArmed(false), 4000);
        }
      }}
    >
      {armed ? confirm : label}
    </button>
  );
}

/** Settings → ຄວາມຈຳ: what she remembers, and forgetting it. */
export function MemoryPanel() {
  const [view, setView] = useState<MemoryView | null>(null);
  const [fact, setFact] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  const load = () => invoke<MemoryView>("memory_view").then(setView).catch((e) => setStatus(String(e)));
  useEffect(() => {
    load();
  }, []);

  async function run(action: () => Promise<unknown>, done: string) {
    try {
      await action();
      setStatus(done);
      load();
    } catch (e) {
      setStatus(`ບໍ່ສຳເລັດ: ${String(e)}`);
    }
  }

  function add(e: React.FormEvent) {
    e.preventDefault();
    if (!fact.trim()) return;
    run(() => invoke("memory_add", { fact }), "ຈື່ໄວ້ແລ້ວ ✓").then(() => setFact(""));
  }

  if (!view) return <div className="settings memory">{status}</div>;

  return (
    <div className="settings memory">
      <div className="settings-head">
        <strong>ຄວາມຈຳ</strong>
      </div>

      <section>
        <div className="mem-label">ສິ່ງທີ່ Black Cat ຈື່ກ່ຽວກັບເຈົ້າ</div>
        <ul className="fact-list">
          {view.facts.map((f) => (
            <li key={f}>
              <span>{f}</span>
              <button type="button" className="text-btn" onClick={() => run(() => invoke("memory_remove", { fact: f }), "ລຶບແລ້ວ")} aria-label={`ລຶບ ${f}`}>
                ລຶບ
              </button>
            </li>
          ))}
          {view.facts.length === 0 && <li className="muted">ຍັງບໍ່ໄດ້ຈື່ຫຍັງ. ບອກລາວວ່າ “ຈື່ໄວ້ວ່າ…” ຫຼື ເພີ່ມຂ້າງລຸ່ມ.</li>}
        </ul>
        <form className="fact-add" onSubmit={add}>
          <input value={fact} onChange={(e) => setFact(e.target.value)} placeholder="ເຊັ່ນ: ຂ້ອຍຊື່ ສົມພອນ, ຂັບ Vios 2012" maxLength={300} aria-label="ສິ່ງທີ່ໃຫ້ຈື່" />
          <button type="submit" className="secondary">
            ເພີ່ມ
          </button>
        </form>
        <div className="row">
          <button type="button" className="text-btn" onClick={() => brain.openMemories()}>
            ແກ້ memories.md
          </button>
          <button type="button" className="text-btn" onClick={() => brain.openPersonality()}>
            ແກ້ບຸກຄະລິກ
          </button>
        </div>
      </section>

      <section>
        <div className="mem-label">ບົດສະຫຼຸບການລົມ · {view.messages} ຂໍ້ຄວາມໃນປະຫວັດ</div>
        <div className="summary-box">{view.summary || <span className="muted">ຍັງບໍ່ມີ: ສະຫຼຸບຫຼັງລົມໄປໄດ້ຈັກໜ່ອຍ.</span>}</div>
      </section>

      <section>
        <div className="mem-label">ຄັງຂໍ້ມູນ</div>
        <div className="note-counts">
          {view.notes.map((n) => (
            <span key={n.key}>
              {n.folder} <strong>{n.count}</strong>
            </span>
          ))}
          <button type="button" className="text-btn" onClick={() => invoke("notes_open_folder")}>
            ເປີດໂຟນເດີ
          </button>
        </div>
      </section>

      {status && <div className="status">{status}</div>}

      <section className="forget">
        <div className="mem-label">ລຶບ</div>
        <div className="muted">ຄັງຂໍ້ມູນ ແລະ ບຸກຄະລິກບໍ່ຖືກລຶບ. memories.md ເກົ່າໄປຢູ່ຖັງຂີ້ເຫຍື້ອ, ກູ້ຄືນໄດ້.</div>
        <div className="row">
          <ConfirmButton
            label="ລຶບການລົມ"
            confirm="ກົດອີກເທື່ອເພື່ອຢືນຢັນ"
            onConfirm={() => run(() => invoke("memory_clear", { everything: false }), "ລຶບປະຫວັດການລົມ ແລະ ບົດສະຫຼຸບແລ້ວ")}
          />
          <ConfirmButton
            label="ລຶບຄວາມຈຳທັງໝົດ"
            confirm="ກົດອີກເທື່ອ: ລຶບທັງໝົດ"
            onConfirm={() => run(() => invoke("memory_clear", { everything: true }), "ລຶບຄວາມຈຳທັງໝົດແລ້ວ. Black Cat ເລີ່ມຮູ້ຈັກເຈົ້າໃໝ່.")}
          />
        </div>
      </section>
    </div>
  );
}
