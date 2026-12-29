import { useEffect, useState } from "react";
import type { Update } from "@tauri-apps/plugin-updater";
import { findUpdate, installUpdate } from "./update";
import "../tools/approval.css";

/** Checks once, a little after start; asks before installing anything. */
export function UpdateCard() {
  const [update, setUpdate] = useState<Update | null>(null);
  const [progress, setProgress] = useState<number | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const id = window.setTimeout(() => findUpdate().then(setUpdate), 15_000);
    return () => window.clearTimeout(id);
  }, []);

  if (!update) return null;

  async function install() {
    if (!update) return;
    setProgress(null);
    try {
      await installUpdate(update, setProgress);
    } catch (e) {
      setProgress(undefined);
      setError(String(e));
    }
  }

  const busy = progress !== undefined;
  return (
    <div className="approval" data-hit role="dialog" aria-labelledby="update-title">
      <div id="update-title" className="approval-title">
        Black Cat ເວີຊັນໃໝ່ {update.version}
      </div>
      {update.body && <div className="approval-note">{update.body}</div>}
      {busy && <div className="approval-what">ກຳລັງດາວໂຫຼດ… {progress != null ? `${progress}%` : ""}</div>}
      {error && <div className="approval-warn">ອັບເດດບໍ່ສຳເລັດ: {error}</div>}
      <div className="approval-actions">
        <button type="button" className="deny" onClick={() => setUpdate(null)} disabled={busy}>
          ພາຍຫຼັງ
        </button>
        <button type="button" className="allow" onClick={install} disabled={busy}>
          ອັບເດດ
        </button>
      </div>
    </div>
  );
}
