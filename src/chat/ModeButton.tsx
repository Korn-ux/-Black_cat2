import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { brain, formatCost, isOverBudget, type ModeView, type Tier } from "../ai/brain";
import "./mode.css";

/** 🟢 Normal / 🔴 High switch in the chat row, with what today and this month cost. */
export function ModeButton({ refresh, disabled }: { refresh: number; disabled?: boolean }) {
  const [view, setView] = useState<ModeView | null>(null);
  /** Asking "past the limit, use High mode anyway?". */
  const [asking, setAsking] = useState(false);

  const load = () => brain.mode().then(setView).catch(() => {});

  useEffect(() => {
    load();
    const off = listen<Tier>("brain-mode", load);
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (refresh) load();
  }, [refresh]);

  // A monthly plan has no Normal/High modes.
  if (!view || view.plan) return null;
  const high = view.mode === "high";
  const model = (high ? view.high : view.normal)?.model ?? "?";
  const limit = view.budget.monthly > 0 ? ` / ງົບ $${view.budget.monthly.toFixed(2)}` : "";
  const title = [
    high ? "🔴 ໂມດລະດັບສູງ: ເກັ່ງ, ໃຊ້ tool ໄດ້ທຸກຢ່າງ (ຄວບຄຸມໜ້າຈໍ, ໄຟລ໌)" : "🟢 ໂມດປົກກະຕິ: ປະຢັດ, ໃຊ້ tool ພື້ນຖານ",
    `model: ${model}`,
    `ມື້ນີ້ ${formatCost(view.today)} · ເດືອນນີ້ ${formatCost(view.month)}${limit} (ປະມານ, ລາຄາແບບຈ່າຍເງິນ)`,
    `ກົດເພື່ອສະຫຼັບເປັນ${high ? "ໂມດປົກກະຕິ" : "ໂມດລະດັບສູງ"}`,
  ].join("\n");

  async function toggle(pastBudget = false) {
    try {
      await brain.setMode(high ? "normal" : "high", pastBudget);
      setAsking(false);
    } catch (err) {
      if (isOverBudget(err)) setAsking(true);
    }
    load();
  }

  return (
    <>
      <button
        type="button"
        className={`chat-btn mode-btn ${view.mode}`}
        disabled={disabled}
        onClick={() => toggle()}
        aria-label={high ? "ໂມດລະດັບສູງ, ກົດເພື່ອສະຫຼັບເປັນໂມດປົກກະຕິ" : "ໂມດປົກກະຕິ, ກົດເພື່ອສະຫຼັບເປັນໂມດລະດັບສູງ"}
        title={title}
      >
        <span className="mode-dot" aria-hidden />
        {high && <span className="mode-cost">{formatCost(view.today)}</span>}
      </button>
      {asking && (
        <OverBudget
          spent={formatCost(view.month)}
          limit={view.budget.monthly}
          onYes={() => toggle(true)}
          onNo={() => setAsking(false)}
        />
      )}
    </>
  );
}

/** "This month is past the limit: use High mode anyway?" */
export function OverBudget(p: { spent: string; limit: number; onYes: () => void; onNo: () => void; inline?: boolean }) {
  return (
    <div className={p.inline ? "over-budget inline" : "over-budget"} role="alertdialog" aria-label="ເກີນງົບ">
      <span>
        💸 ເດືອນນີ້ໃຊ້ໄປ {p.spent} ຮອດງົບ ${p.limit.toFixed(2)} ແລ້ວ. ໃຊ້ໂມດລະດັບສູງຕໍ່ຮອດທ້າຍເດືອນບໍ?
      </span>
      <span className="row">
        <button type="button" onClick={p.onYes}>
          ໃຊ້ຕໍ່
        </button>
        <button type="button" onClick={p.onNo}>
          ບໍ່
        </button>
      </span>
    </div>
  );
}
