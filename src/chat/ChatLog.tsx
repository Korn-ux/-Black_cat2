import { useEffect, useRef, useState } from "react";
import type { SavedStep, SavedWork } from "../ai/brain";
import { badgeOf, docs, isImageWork } from "../docs/docs";
import { Glyph, StepMark } from "./glyphs";
import { stepsSummary, thinkingText } from "./progress";
import { baseName, quoteLine, type Turn } from "./turns";

interface ListProps {
  turns: Turn[];
  /** The message whose answer the bubble shows. */
  openKey: number | null;
  onPick: (key: number) => void;
  /** Drop a message that is still waiting to be sent. */
  onUnqueue: (key: number) => void;
  /** Reply to this message (the next one goes with it and her answer). */
  onReply: (key: number) => void;
  /** Put this message back in the input box to change and send again. */
  onReuse: (key: number) => void;
  /** Delete this message and her answer (asked first). */
  onDelete: (key: number) => void;
  onClose: () => void;
}

/** Side menu right of the chat: the messages sent in this chat. Clicking one
 *  shows her answer to it in the bubble; ↩ replies to it, ✎ uses it again,
 *  🗑 (on the picked one) deletes it and her answer. */
export function SentList({ turns, openKey, onPick, onUnqueue, onReply, onReuse, onDelete, onClose }: ListProps) {
  const listRef = useRef<HTMLOListElement>(null);
  /** The message whose delete button was pressed (waiting for "yes"). */
  const [confirm, setConfirm] = useState<number | null>(null);

  // A new message: keep the newest in view.
  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [turns.length]);

  return (
    <section className="chat-list chat-side right" data-hit aria-label="ຂໍ້ຄວາມທີ່ສົ່ງ">
      <header>
        <h2>ຂໍ້ຄວາມທີ່ສົ່ງ</h2>
        <button type="button" className="chat-side-x" onClick={onClose} aria-label="ປິດລາຍການຂໍ້ຄວາມ" title="ປິດ">
          <Glyph name="close" size={12} />
        </button>
      </header>
      {!turns.length && <p className="chat-list-empty">ຍັງບໍ່ໄດ້ສົ່ງຫຍັງໃນບົດນີ້</p>}
      {turns.length > 0 && (
        <ol ref={listRef} className="sent-list">
          {turns.map((t) =>
            confirm === t.key ? (
              <li key={t.key} className="chat-item confirm">
                <span className="chat-item-ask">ລົບ “{quoteLine(t.user)}” ແລະ ຄຳຕອບຂອງນາງ? Black Cat ຈະລືມເລື່ອງນີ້.</span>
                <span className="chat-item-btns">
                  <button type="button" className="chat-item-no" onClick={() => setConfirm(null)} autoFocus>
                    ບໍ່
                  </button>
                  <button
                    type="button"
                    className="chat-item-yes"
                    onClick={() => {
                      setConfirm(null);
                      onDelete(t.key);
                    }}
                  >
                    ລົບ
                  </button>
                </span>
              </li>
            ) : (
            <li key={t.key} className={`sent ${t.status} ${t.key === openKey ? "current" : ""}`}>
              <button
                type="button"
                className="sent-open"
                onClick={() => onPick(t.key)}
                disabled={t.status === "queued"}
                aria-current={t.key === openKey}
                title={t.user}
              >
                {t.quote && (
                  <span className="sent-quote" title={t.quote}>
                    <Glyph name="reply" size={11} /> {t.quote}
                  </span>
                )}
                <span className="sent-text">{t.user}</span>
                {(t.pics > 0 || t.files.length > 0 || t.status !== "done") && (
                  <span className="sent-tags">
                    {t.pics > 0 && (
                      <span className="turn-tag">
                        <Glyph name="image" size={12} /> {t.pics}
                      </span>
                    )}
                    {t.files.length > 0 && (
                      <span className="turn-tag" title={t.files.map(baseName).join("\n")}>
                        <Glyph name="file" size={12} /> {t.files.length}
                      </span>
                    )}
                    {t.status === "queued" && <span className="turn-tag">ລໍຖ້າ</span>}
                    {t.status === "answering" && <span className="turn-tag">ກຳລັງຕອບ…</span>}
                    {t.status === "failed" && <span className="turn-tag">ບໍ່ສຳເລັດ</span>}
                  </span>
                )}
              </button>
              {t.status === "queued" ? (
                <button type="button" className="turn-x" onClick={() => onUnqueue(t.key)} aria-label="ບໍ່ສົ່ງຂໍ້ຄວາມນີ້" title="ບໍ່ສົ່ງ">
                  <Glyph name="close" size={12} />
                </button>
              ) : (
                <span className="sent-acts">
                  {t.status === "done" && (
                    <button type="button" className="turn-x" onClick={() => onReply(t.key)} aria-label="ຕອບກັບຂໍ້ຄວາມນີ້" title="ຕອບກັບ: ລົມເລື່ອງນີ້ຕໍ່">
                      <Glyph name="reply" size={13} />
                    </button>
                  )}
                  <button type="button" className="turn-x" onClick={() => onReuse(t.key)} aria-label="ໃຊ້ຂໍ້ຄວາມນີ້ອີກ" title="ໃຊ້ອີກ: ເອົາໃສ່ກ່ອງພິມ ເພື່ອແກ້ ແລ້ວສົ່ງໃໝ່">
                    <Glyph name="edit" size={13} />
                  </button>
                  {t.key === openKey && t.status !== "answering" && (
                    <button type="button" className="turn-x" onClick={() => setConfirm(t.key)} aria-label="ລົບຂໍ້ຄວາມນີ້" title="ລົບຂໍ້ຄວາມນີ້ ແລະ ຄຳຕອບ">
                      <Glyph name="trash" size={13} />
                    </button>
                  )}
                </span>
              )}
            </li>
            ),
          )}
        </ol>
      )}
    </section>
  );
}

interface ReplyProps {
  /** The message picked in the list (or being answered). */
  turn: Turn | undefined;
  /** While it is being answered: the live steps and files (else the turn's saved ones). */
  liveSteps: SavedStep[];
  liveWorks: SavedWork[];
  /** Seconds since it was sent, while answering. */
  elapsed: number;
  /** Reply text streaming in, when `turn` is being answered. */
  streaming: string;
  /** Opening a file failed (moved, deleted). */
  onError: (message: string) => void;
  /** Reply to the message shown. */
  onReply: (key: number) => void;
}

/** Her answer to one message, in the bubble above the input box: the steps
 *  she took (one line, opens into the list), her words, then the files she made. */
export function ReplyBubble({ turn, liveSteps, liveWorks, elapsed, streaming, onError, onReply }: ReplyProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [stepsOpen, setStepsOpen] = useState(false);
  const answering = turn?.status === "answering";

  // Another message picked: start at the top of its answer, steps folded.
  useEffect(() => {
    if (ref.current) ref.current.scrollTop = 0;
    setStepsOpen(false);
  }, [turn?.key]);
  // Streaming: keep the newest text in view.
  useEffect(() => {
    const el = ref.current;
    if (el && streaming) el.scrollTop = el.scrollHeight;
  }, [streaming]);

  if (!turn || turn.status === "queued") return null;
  const steps = answering ? liveSteps : turn.steps;
  const works = answering ? liveWorks : turn.works;
  const imageWorks = works.filter((w) => isImageWork(w.name));
  const otherWorks = works.filter((w) => !isImageWork(w.name));
  const text = answering ? streaming || (steps.length ? "" : thinkingText(elapsed, steps)) : turn.reply;
  const thinking = answering && !streaming;
  return (
    <div className={`bubble reply ${turn.status === "failed" ? "failed" : ""}`} ref={ref}>
      <div className="reply-q">
        <span className="reply-q-text" title={turn.quote ? `ຕອບກັບ: ${turn.quote}\n${turn.user}` : turn.user}>
          {turn.quote && <Glyph name="reply" size={11} />} {turn.user}
        </span>
        {turn.status === "done" && (
          <button type="button" className="reply-q-btn" onClick={() => onReply(turn.key)} title="ຕອບກັບຂໍ້ນີ້: ລົມເລື່ອງນີ້ຕໍ່">
            <Glyph name="reply" size={12} /> ຕອບກັບ
          </button>
        )}
      </div>
      {steps.length > 0 && (
        <StepsLine steps={steps} answering={answering} seconds={answering ? elapsed : turn.secs} open={stepsOpen} onToggle={() => setStepsOpen((o) => !o)} />
      )}
      {(text || !steps.length) && <div className={`reply-text ${thinking ? "thinking" : ""}`}>{text || "…"}</div>}
      {imageWorks.length > 0 && (
        <div className="reply-images" aria-label="ຮູບທີ່ສ້າງ">
          {imageWorks.map((w) => (
            <GeneratedImageCard key={w.path} work={w} onError={onError} />
          ))}
        </div>
      )}
      {otherWorks.length > 0 && (
        <ul className="reply-works" aria-label="ຜົນງານ">
          {otherWorks.map((w) => (
            <li key={w.path}>
              <button type="button" onClick={() => docs.focus(w.path).catch((e) => onError(String(e)))} title={w.path}>
                <span className="work-badge">{badgeOf(w.name)}</span>
                <span className="work-name">{w.name}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

const imageCache = new Map<string, string>();

function GeneratedImageCard({ work, onError }: { work: SavedWork; onError: (msg: string) => void }) {
  const [src, setSrc] = useState<string | null>(() => imageCache.get(work.path) ?? null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (imageCache.has(work.path)) {
      setSrc(imageCache.get(work.path)!);
      setFailed(false);
      return;
    }
    let alive = true;
    docs
      .imageData(work.path)
      .then((dataUrl) => {
        if (!alive) return;
        imageCache.set(work.path, dataUrl);
        setSrc(dataUrl);
      })
      .catch(() => {
        if (alive) setFailed(true);
      });
    return () => {
      alive = false;
    };
  }, [work.path]);

  return (
    <div className="reply-img-card">
      {src ? (
        <button
          type="button"
          className="reply-img-preview"
          onClick={() => docs.focus(work.path).catch((e) => onError(String(e)))}
          title="ກົດເພື່ອເປີດເບິ່ງຂະໜາດເຕັມ"
        >
          <img src={src} alt={work.name} />
        </button>
      ) : (
        <div className="reply-img-placeholder">{failed ? "ໂຫຼດຕົວຢ່າງຮູບບໍ່ໄດ້" : "ກຳລັງໂຫຼດຮູບ…"}</div>
      )}
      <div className="reply-img-bar">
        <span className="reply-img-name" title={work.path}>
          {work.name}
        </span>
        <span className="reply-img-actions">
          <button type="button" onClick={() => docs.focus(work.path).catch((e) => onError(String(e)))} title="ເປີດຮູບ">
            ເປີດ
          </button>
          <button type="button" onClick={() => docs.reveal(work.path).catch((e) => onError(String(e)))} title="ເປີດໂຟນເດີ">
            ໂຟນເດີ
          </button>
        </span>
      </div>
    </div>
  );
}

/** One line for the steps ("ກຳລັງອ່ານໜ້າຈໍ… · ຂັ້ນ 3 · 12 ວິ"); opens into the full list. */
function StepsLine({
  steps,
  answering,
  seconds,
  open,
  onToggle,
}: {
  steps: SavedStep[];
  answering: boolean;
  seconds: number;
  open: boolean;
  onToggle: () => void;
}) {
  const failed = steps.some((s) => s.status === "error" || s.status === "denied");
  const label = answering ? thinkingText(0, steps) : stepsSummary(steps);
  const mark: SavedStep["status"] = answering ? "running" : failed ? "error" : "done";
  return (
    <div className={`reply-steps ${failed && !answering ? "bad" : ""}`}>
      <button type="button" className="reply-steps-head" onClick={onToggle} aria-expanded={open} title={open ? "ເຊື່ອງຂັ້ນຕອນ" : "ເບິ່ງທຸກຂັ້ນ"}>
        <StepMark status={mark} />
        <span className="reply-steps-label">{label}</span>
        <span className="reply-steps-meta">
          {answering && `ຂັ້ນ ${steps.length}`}
          {answering && seconds > 0 && " · "}
          {seconds > 0 && `${seconds} ວິ`}
        </span>
        <span className={`reply-steps-caret ${open ? "open" : ""}`} aria-hidden>
          <Glyph name="caret" size={12} />
        </span>
      </button>
      {open && (
        <ol className="reply-steps-list">
          {steps.map((s, i) => (
            <li key={i} className={s.status} title={s.detail || s.summary}>
              <StepMark status={s.status} />
              <span>{s.summary}</span>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}
