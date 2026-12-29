import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { brain, type CheckpointSummary, type SkillSuggestion } from "../ai/brain";
import { finished, jobs, stageText, useJobs, visibleJobs } from "../agents/jobs";
import { docs } from "../docs/docs";
import { Glyph } from "./glyphs";
import "./status-dock.css";

interface Props {
  busy: boolean;
  watchScreen: boolean;
  onStopWatch: () => void;
  onResumeChat: (cp: CheckpointSummary) => void;
  onCreateSkill: (s: SkillSuggestion) => void;
  onError: (message: string) => void;
}

/** Unified, collapsible status dock above the chat input: combines Watch Screen,
 *  recoverable checkpoints, repeated-workflow skill suggestions, and background
 *  team jobs into one tidy container so multiple banners never stack. */
export function StatusDock({ busy, watchScreen, onStopWatch, onResumeChat, onCreateSkill, onError }: Props) {
  const allJobs = useJobs();
  const [dismissedJobs, setDismissedJobs] = useState<Set<number>>(() => new Set());
  const [checkpoints, setCheckpoints] = useState<CheckpointSummary[]>([]);
  const [suggestions, setSuggestions] = useState<SkillSuggestion[]>([]);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    brain.checkpointList().then(setCheckpoints).catch(() => {});
    brain.skillSuggestionsList().then(setSuggestions).catch(() => {});
    const offCp = listen<CheckpointSummary[]>("checkpoints-changed", (e) => setCheckpoints(e.payload));
    const offSug = listen<SkillSuggestion[]>("skill-suggestions-changed", (e) => setSuggestions(e.payload));
    return () => {
      offCp.then((f) => f());
      offSug.then((f) => f());
    };
  }, []);

  const shownJobs = visibleJobs(allJobs, dismissedJobs);
  const totalCount = (watchScreen ? 1 : 0) + checkpoints.length + suggestions.length + shownJobs.length;
  if (totalCount === 0) return null;

  const dismissJob = (id: number) => setDismissedJobs((d) => new Set(d).add(id));
  const dismissCp = (id: string) => {
    brain.checkpointDismiss(id).then(setCheckpoints).catch((e) => onError(String(e)));
  };
  const dismissSug = (sig: string) => {
    brain.skillSuggestionDismiss(sig).then(setSuggestions).catch((e) => onError(String(e)));
  };
  const createSkill = (s: SkillSuggestion) => {
    dismissSug(s.signature);
    onCreateSkill(s);
  };
  const resumeCp = (cp: CheckpointSummary) => {
    if (cp.kind === "chat") {
      if (!busy) onResumeChat(cp);
      return;
    }
    brain.jobResume(cp.id).catch((e) => onError(String(e)));
  };

  const openJobs = shownJobs.filter((j) => !finished(j.stage)).length;
  const parts: string[] = [];
  if (watchScreen) parts.push("ກຳລັງເບິ່ງໜ້າຈໍ");
  if (shownJobs.length) parts.push(openJobs > 0 ? `ທີມກຳລັງເຮັດ ${openJobs}` : `ວຽກທີມ ${shownJobs.length}`);
  if (checkpoints.length) parts.push(`ຄ້າງ ${checkpoints.length}`);
  if (suggestions.length) parts.push(`ແນະນຳ Skill ${suggestions.length}`);

  // When only 1 item exists, show it inline directly; when 2+ items exist, fold
  // behind a single 1-line summary bar the user can expand on demand.
  const collapsible = totalCount > 1;
  const expanded = !collapsible || open;

  return (
    <section className="status-dock" aria-label="ສະຖານະການເຮັດວຽກ">
      {collapsible && (
        <button
          type="button"
          className="status-dock-head"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
        >
          <span className={`status-dock-dot ${watchScreen || openJobs > 0 ? "live" : ""}`} aria-hidden />
          <span className="status-dock-summary">{parts.join(" · ")}</span>
          <span className="status-dock-toggle">{open ? "ຫຍໍ້ ▴" : `ເບິ່ງ (${totalCount}) ▾`}</span>
        </button>
      )}

      {expanded && (
        <ul className="status-dock-list">
          {watchScreen && (
            <li className="dock-row dock-watch">
              <span className="watch-dot" aria-hidden />
              <span className="dock-text">
                <span className="dock-title">ກຳລັງເບິ່ງໜ້າຈໍ</span>
                <span className="dock-sub">ແຄັບສົ່ງອັດຕະໂນມັດຕອນຖາມ</span>
              </span>
              <button type="button" className="dock-btn" onClick={onStopWatch}>
                ປິດ
              </button>
            </li>
          )}

          {checkpoints.map((cp) => (
            <li key={cp.id} className="dock-row dock-warn">
              <span className="dock-mark" aria-hidden>
                <Glyph name="warn" size={12} />
              </span>
              <span className="dock-text" title={cp.error || cp.title}>
                <span className="dock-title">
                  {cp.kind === "chat" ? "ແຊັດຄ້າງ" : "ວຽກທີມຄ້າງ"} · {cp.title}
                </span>
                <span className="dock-sub">{cp.error ? cp.error.slice(0, 56) : "ບັນທຶກສະຖານະໄວ້ແລ້ວ"}</span>
              </span>
              <button
                type="button"
                className="dock-btn"
                disabled={cp.kind === "chat" && busy}
                onClick={() => resumeCp(cp)}
              >
                ເຮັດຕໍ່
              </button>
              <button type="button" className="dock-x" onClick={() => dismissCp(cp.id)} aria-label="ປິດ">
                <Glyph name="close" size={11} />
              </button>
            </li>
          ))}

          {suggestions.map((s) => (
            <li key={s.signature} className="dock-row">
              <span className="dock-mark" aria-hidden>
                <Glyph name="plus" size={12} />
              </span>
              <span className="dock-text" title={`${s.signature}\n${s.steps_summary}`}>
                <span className="dock-title">
                  ວຽກຊໍ້າ {s.count} ຄັ້ງ · {s.signature}
                </span>
                <span className="dock-sub">{s.sample_prompt || s.steps_summary}</span>
              </span>
              <button type="button" className="dock-btn" disabled={busy} onClick={() => createSkill(s)}>
                ສ້າງ Skill
              </button>
              <button type="button" className="dock-x" onClick={() => dismissSug(s.signature)} aria-label="ປິດ">
                <Glyph name="close" size={11} />
              </button>
            </li>
          ))}

          {shownJobs.map((j) => {
            const done = finished(j.stage);
            const path = j.stage.kind === "done" ? j.stage.path : null;
            const bad = j.stage.kind === "failed";
            return (
              <li key={j.id} className={`dock-row ${bad ? "dock-warn" : ""}`}>
                <span className="dock-mark" aria-hidden>
                  {done ? <Glyph name={bad ? "warn" : "check"} size={12} /> : <span className="job-spin" />}
                </span>
                <span className="dock-text" title={`${j.label} · ${j.title}\n${stageText(j.stage)}`}>
                  <span className="dock-title">
                    {j.label} · {j.title}
                  </span>
                  <span className="dock-sub">{stageText(j.stage)}</span>
                </span>
                {path && (
                  <button
                    type="button"
                    className="dock-btn"
                    onClick={() => docs.focus(path).catch((e) => onError(String(e)))}
                    title={path}
                  >
                    ເປີດ
                  </button>
                )}
                {done ? (
                  <button type="button" className="dock-x" onClick={() => dismissJob(j.id)} aria-label="ເຊື່ອງ">
                    <Glyph name="close" size={11} />
                  </button>
                ) : (
                  <button
                    type="button"
                    className="dock-x"
                    onClick={() => jobs.cancel(j.id).catch((e) => onError(String(e)))}
                    aria-label={`ຍົກເລີກ ${j.title}`}
                    title="ຍົກເລີກວຽກນີ້"
                  >
                    <Glyph name="stop" size={11} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
