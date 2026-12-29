import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  brain,
  errorText,
  formatCost,
  isOverBudget,
  isPose,
  localTimeString,
  needsSettings,
  type CheckpointSummary,
  type OpenChat,
  type Pose,
  type SavedWork,
  type SkillSuggestion,
} from "../ai/brain";
import { voice, type ListenPhase } from "../voice/voice";
import { tools, type Step } from "../tools/tools";
import { Glyph } from "./glyphs";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "./chat.css";
import "./log.css";
import "./chat-items.css";
import { StatusDock } from "./StatusDock";
import { ChatList } from "./ChatList";
import { ReplyBubble, SentList } from "./ChatLog";
import { type Attached } from "./images";
import { addDocs, canSend, defaultText, MAX_DOCS, MAX_PICS, type AttachedDoc } from "./attach";
import { useAttachments } from "./useAttachments";
import { MAX_VIDEOS, videoContextNote, type AttachedVideo } from "./video";
import { Outgoing } from "./Outgoing";
import { ModeButton, OverBudget } from "./ModeButton";
import { baseName, newTurn, nextQueued, patchTurn, quoteLine, takeQueued, turnsFrom, type Turn } from "./turns";

/** An earlier message and her answer, which a new message replies to. */
type Quote = { user: string; reply: string };
/** What goes with a queued message besides its words. */
type Extras = { pics: Attached[]; docs: AttachedDoc[]; videos: AttachedVideo[]; quote: Quote | null };

/** Text from the voice side (a transcript or a notice). `n` makes repeats distinct. */
export interface VoiceInput {
  text: string;
  n: number;
}

interface Props {
  /** Reply text started streaming in. */
  onTalk: () => void;
  /** Reply finished. `spoken`: it is still being read aloud. */
  onReplyDone: (pose: Pose | null, spoken: boolean) => void;
  onOpenSettings: () => void;
  onClose: () => void;
  voiceInput: VoiceInput | null;
  /** A voice message to show in the bubble (errors, hints). */
  voiceNotice: VoiceInput | null;
  phase: ListenPhase;
  /** Tool steps of the message being answered. */
  steps: Step[];
  /** True while Black Cat is actively controlling the screen (auto-collapses chat). */
  controlling?: boolean;
  /** A new message is about to be sent (clear old steps). */
  onSendStart: () => void;
}

export function ChatPanel(props: Props) {
  const { onTalk, onReplyDone, onOpenSettings, onClose, voiceInput, voiceNotice, phase, steps, controlling = false, onSendStart } = props;
  /** Files she wrote while answering the current message (shown under her answer). */
  const [liveWorks, setLiveWorks] = useState<SavedWork[]>([]);
  /** The open chat (0 = a new one, saved with its first message). */
  const [chatId, setChatId] = useState(0);
  /** What the user sent in this chat and her answers, plus messages waiting their turn. */
  const [turns, setTurns] = useState<Turn[]>([]);
  /** The message whose answer is shown. */
  const [openKey, setOpenKey] = useState<number | null>(null);
  /** The saved chats side menu is open (remembered across restarts). */
  const [showChats, setShowChats] = useState(() => {
    try {
      return localStorage.getItem("blackcat.chatsOpen") === "1";
    } catch {
      return false;
    }
  });
  const [streaming, setStreaming] = useState("");
  const [retryStatus, setRetryStatus] = useState<string | null>(null);
  /** Compact 1-line mode to keep the desktop uncluttered during multi-step tasks. */
  const [compact, setCompact] = useState(false);
  /** Always starts OFF for privacy; cleared automatically on emergency stop. */
  const [watchScreen, setWatchScreen] = useState(false);
  const watchRef = useRef(false);
  watchRef.current = watchScreen;
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [input, setInput] = useState("");
  /** Pictures, videos and files waiting to be sent with the next message. */
  const attach = useAttachments(setNotice);
  const { pics, setPics, docs, setDocs, videos, setVideos } = attach;
  /** The earlier message (and her answer) the next one replies to. */
  const [replyTo, setReplyTo] = useState<Quote | null>(null);
  /** She said High mode is needed for this message (the text to send again). */
  const [suggest, setSuggest] = useState<string | null>(null);
  /** Bumped after each reply so the mode button's spending is current. */
  const [replies, setReplies] = useState(0);
  /** Switching to High mode for `text` hit the monthly limit: ask first. */
  const [overBudget, setOverBudget] = useState<{ text: string; spent: string; limit: number } | null>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const busyRef = useRef(false);
  /** Keys for new turns (saved ones are numbered from 1 when a chat loads). */
  const keyRef = useRef(1_000_000);
  /** Pictures, files and the replied-to message of queued messages, by turn key. */
  const queuedFiles = useRef(new Map<number, Extras>());
  /** Seconds since the message was sent, while waiting for her. */
  const [elapsed, setElapsed] = useState(0);
  /** Latest turns and typed text, for the stop listener. */
  const live = useRef({ turns, input, steps });
  live.current = { turns, input, steps };

  function showChat(chat: OpenChat) {
    const loaded = turnsFrom(chat.lines);
    setChatId(chat.id);
    setTurns(loaded);
    setOpenKey(loaded.length ? loaded[loaded.length - 1].key : null);
    setSuggest(null);
    setOverBudget(null);
    setReplyTo(null);
  }

  /** Reply to an earlier message: the next one goes with it and her answer. */
  function replyToTurn(key: number) {
    const t = turns.find((x) => x.key === key);
    if (!t) return;
    setReplyTo({ user: t.user, reply: t.reply });
    inputRef.current?.focus();
  }

  /** An earlier message back in the box (after anything typed), with its files. */
  function reuseTurn(key: number) {
    const t = turns.find((x) => x.key === key);
    if (!t) return;
    setInput((i) => (i.trim() ? `${i.trimEnd()}\n\n${t.user}` : t.user));
    if (t.files.length) setDocs((d) => addDocs(d, t.files.map((path) => ({ path, name: baseName(path) }))).docs);
    inputRef.current?.focus();
  }

  // Auto-collapse chat into Compact Mode while Black Cat is controlling the screen so
  // the chat window never covers the app she is clicking or typing in.
  useEffect(() => {
    if (controlling) setCompact(true);
  }, [controlling]);

  // Retry progress during transient disconnects ("ກຳລັງລອງເຊື່ອມຕໍ່ໃໝ່…").
  useEffect(() => {
    const off = listen<string>("reply-status", ({ payload }) => {
      setRetryStatus(payload || null);
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  // A file she wrote: show it under the answer being written.
  useEffect(() => {
    const off = listen<string>("doc-written", ({ payload }) => {
      if (!busyRef.current) return;
      setLiveWorks((w) => (w.some((x) => x.path === payload) ? w : [...w, { path: payload, name: baseName(payload) }]));
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  useEffect(() => {
    brain.chatCurrent().then(showChat).catch(() => {});
    inputRef.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** The sent-messages side menu is open (on unless the user closed it). */
  const [showSent, setShowSent] = useState(() => {
    try {
      return localStorage.getItem("blackcat.sentOpen") !== "0";
    } catch {
      return true;
    }
  });

  useEffect(() => {
    try {
      localStorage.setItem("blackcat.chatsOpen", showChats ? "1" : "0");
      localStorage.setItem("blackcat.sentOpen", showSent ? "1" : "0");
    } catch {
      // Private storage off: it just won't be remembered.
    }
  }, [showChats, showSent]);

  useEffect(() => {
    if (voiceNotice) setNotice(voiceNotice.text);
  }, [voiceNotice]);

  useEffect(() => {
    if (voiceInput) enqueue(voiceInput.text);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voiceInput]);

  // Any stop (the stop button, Esc, Ctrl+Alt+P) also holds the waiting
  // messages: they go back to the input box instead of being sent.
  useEffect(() => {
    const off = listen("tool-stopped", () => {
      setWatchScreen(false);
      const r = takeQueued(live.current.turns, live.current.input);
      if (r.turns === live.current.turns) return;
      const waiting = live.current.turns.flatMap((t) => (t.status === "queued" ? [queuedFiles.current.get(t.key)] : []));
      const waitingPics = waiting.flatMap((w) => w?.pics ?? []);
      const waitingDocs = waiting.flatMap((w) => w?.docs ?? []);
      const waitingQuote = waiting.find((w) => w?.quote)?.quote ?? null;
      queuedFiles.current.clear();
      setTurns(r.turns);
      setInput(r.input);
      if (waitingPics.length) setPics((p) => [...p, ...waitingPics].slice(0, MAX_PICS));
      if (waitingDocs.length) setDocs((d) => addDocs(d, waitingDocs).docs);
      if (waitingQuote) setReplyTo((q) => q ?? waitingQuote);
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  // She is free and a message is waiting: send it.
  useEffect(() => {
    const off = listen<boolean>("chat-compact-set", ({ payload }) => setCompact(!!payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (busy) return;
    const next = nextQueued(turns);
    if (next) answer(next);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [busy, turns]);

  /** Add a message to the chat; it is sent as soon as she is free. */
  function enqueue(
    text: string,
    images: Attached[] = [],
    files: AttachedDoc[] = [],
    quote: Quote | null = null,
    vids: AttachedVideo[] = [],
  ) {
    const key = ++keyRef.current;
    if (images.length || files.length || vids.length || quote) {
      queuedFiles.current.set(key, { pics: images, docs: files, videos: vids, quote });
    }
    const paths = files.map((f) => f.path);
    const frameCount = vids.reduce((n, v) => n + v.frames.length, 0);
    setTurns((t) => [...t, newTurn(key, text, images.length + frameCount, paths, quote ? quoteLine(quote.user) : "")]);
  }

  async function answer(turn: Turn) {
    if (busyRef.current) return;
    busyRef.current = true;
    const {
      pics: images,
      docs: files,
      videos: vids,
      quote,
    } = queuedFiles.current.get(turn.key) ?? { pics: [], docs: [], videos: [], quote: null };
    queuedFiles.current.delete(turn.key);
    onSendStart();
    setNotice(null);
    setSuggest(null);
    setStreaming("");
    setLiveWorks([]);
    setBusy(true);
    setTurns((t) => patchTurn(t, turn.key, { status: "answering" }));
    setOpenKey(turn.key);
    let talking = false;
    let unlisten: (() => void) | null = null;
    try {
      // Inside the try: if listening fails, finally still frees the chat.
      unlisten = await listen<string>("reply-chunk", ({ payload }) => {
        if (!talking) {
          talking = true;
          onTalk();
        }
        setStreaming((s) => s + payload);
      });
      const allImages = [
        ...images.map(({ media_type, base64 }) => ({ media_type, base64 })),
        ...vids.flatMap((v) => v.frames.map(({ media_type, base64 }) => ({ media_type, base64 }))),
      ].slice(0, 16);
      const reply = await brain.send(
        turn.user,
        localTimeString(),
        allImages,
        files.map((f) => f.path),
        quote,
        watchRef.current,
        videoContextNote(vids),
      );
      const text = [reply.text, reply.notice, reply.error ? errorText(reply.error) : null].filter(Boolean).join("\n") || "…";
      const { steps: done, works, secs } = reply.extra;
      setTurns((t) => patchTurn(t, turn.key, { status: "done", id: reply.message, reply: text, steps: done, works, secs }));
      setChatId(reply.chat);
      if (reply.suggest_high !== null) setSuggest(turn.user);
      onReplyDone(isPose(reply.pose) ? reply.pose : null, reply.spoken);
    } catch (err) {
      onReplyDone(null, false);
      // Not saved: show why, and put the message back in the box to try again.
      const tried = live.current.steps.map(({ summary, status }) => ({ summary, status }));
      setTurns((t) => patchTurn(t, turn.key, { status: "failed", reply: errorText(err), steps: tried }));
      setInput((i) => i || turn.user);
      if (images.length) setPics((p) => (p.length ? p : images));
      if (files.length) setDocs((d) => (d.length ? d : files));
      if (vids.length) setVideos((v) => (v.length ? v : vids));
      if (quote) setReplyTo((q) => q ?? quote);
      if (needsSettings(err)) window.setTimeout(onOpenSettings, 1800);
    } finally {
      unlisten?.();
      setStreaming("");
      setBusy(false);
      busyRef.current = false;
      setReplies((n) => n + 1);
    }
  }

  async function resumeChat(cp: CheckpointSummary) {
    if (busyRef.current) return;
    busyRef.current = true;
    const key = ++keyRef.current;
    onSendStart();
    setNotice(null);
    setSuggest(null);
    setStreaming("");
    setLiveWorks([]);
    setBusy(true);
    setTurns((t) => [...t, { ...newTurn(key, `↺ ເຮັດຕໍ່: ${cp.title}`, 0, [], ""), status: "answering" }]);
    setOpenKey(key);
    let talking = false;
    let unlisten: (() => void) | null = null;
    try {
      unlisten = await listen<string>("reply-chunk", ({ payload }) => {
        if (!talking) {
          talking = true;
          onTalk();
        }
        setStreaming((s) => s + payload);
      });
      const reply = await brain.chatResume(cp.id, localTimeString());
      const text = [reply.text, reply.notice, reply.error ? errorText(reply.error) : null].filter(Boolean).join("\n") || "…";
      const { steps: done, works, secs } = reply.extra;
      setTurns((t) => patchTurn(t, key, { status: "done", id: reply.message, reply: text, steps: done, works, secs }));
      setChatId(reply.chat);
      onReplyDone(isPose(reply.pose) ? reply.pose : null, reply.spoken);
    } catch (err) {
      onReplyDone(null, false);
      setTurns((t) => patchTurn(t, key, { status: "failed", reply: errorText(err) }));
    } finally {
      unlisten?.();
      setStreaming("");
      setRetryStatus(null);
      setBusy(false);
      busyRef.current = false;
      setReplies((n) => n + 1);
    }
  }

  function unqueue(key: number) {
    queuedFiles.current.delete(key);
    setTurns((t) => t.filter((x) => x.key !== key || x.status !== "queued"));
  }

  /** Delete a message and her answer (a failed one was never saved: it just leaves the list). */
  async function deleteTurn(key: number) {
    const i = turns.findIndex((x) => x.key === key);
    const t = turns[i];
    if (!t || t.status === "answering" || t.status === "queued") return;
    try {
      if (t.id) await brain.chatDeleteTurn(chatId, t.id);
    } catch (err) {
      return setNotice(String(err));
    }
    // The list may have changed while waiting: pick the neighbour from the latest one.
    const now = live.current.turns;
    const at = now.findIndex((x) => x.key === key);
    setTurns((all) => all.filter((x) => x.key !== key));
    setOpenKey((open) => (open === key ? ((now[at - 1] ?? now[at + 1])?.key ?? null) : open));
    setReplyTo((q) => (q && q.user === t.user && q.reply === t.reply ? null : q));
  }

  async function openChat(id: number) {
    if (busy) return;
    try {
      showChat(await brain.chatOpen(id));
      setNotice(null);
      inputRef.current?.focus();
    } catch (err) {
      setNotice(String(err));
    }
  }

  /** Delete a saved chat; true when it is gone (the list drops it only then). */
  async function deleteChat(id: number): Promise<boolean> {
    if (busyRef.current && id === chatId) {
      setNotice("ລໍໃຫ້ນາງຕອບແລ້ວກ່ອນ ຈຶ່ງລົບບົດນີ້ໄດ້");
      return false;
    }
    try {
      const now = await brain.chatDelete(id);
      if (now.id !== chatId) showChat(now);
      return true;
    } catch (err) {
      setNotice(String(err));
      return false;
    }
  }

  async function switchAndRetry(text: string, pastBudget = false) {
    try {
      await brain.setMode("high", pastBudget);
      setOverBudget(null);
      enqueue(text);
    } catch (err) {
      if (!isOverBudget(err)) return setNotice(String(err));
      const v = await brain.mode().catch(() => null);
      setOverBudget({ text, spent: v ? formatCost(v.month) : "?", limit: v?.budget.monthly ?? 0 });
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    const typed = input.trim();
    if (!typed && !pics.length && !docs.length && !videos.length) return;
    // A picture, video or file alone still needs words for the model.
    const folderCount = docs.filter((d) => d.isFolder).length;
    const text = typed || defaultText(pics.length, docs.length, videos.length, folderCount);
    const images = pics;
    const files = docs;
    const vids = videos;

    switch (text) {
      case "/settings":
      case "/key":
        setInput("");
        onOpenSettings();
        return;
      case "/memories":
        setInput("");
        brain.openMemories().catch((err) => setNotice(String(err)));
        return;
      case "/personality":
        setInput("");
        brain.openPersonality().catch((err) => setNotice(String(err)));
        return;
      case "/reset":
        if (busy) return setNotice("ລໍໃຫ້ນາງຕອບແລ້ວກ່ອນ ຈຶ່ງລືມການລົມໄດ້");
        setInput("");
        try {
          await brain.resetMemory();
          showChat({ id: 0, lines: [] });
          setNotice("ລືມການລົມໝົດແລ້ວ ເລີ່ມໃໝ່ເດີ້ ✨ (memories.md ຍັງຢູ່)");
        } catch (err) {
          setNotice(String(err));
        }
        return;
    }
    setInput("");
    attach.clear();
    setReplyTo(null);
    enqueue(text, images, files, replyTo, vids);
  }

  const listening =
    phase === "listening" ? "🎙️ ກຳລັງຟັງ… (ປ່ອຍປຸ່ມເມື່ອເວົ້າແລ້ວ)" : phase === "transcribing" ? "✍️ ກຳລັງແປງສຽງ…" : null;
  const bubble = listening ?? retryStatus ?? notice;
  const waiting = turns.filter((t) => t.status === "queued").length;
  const sendable = canSend(input, pics.length, docs.length, videos.length);
  const activeStep = [...steps].reverse().find((s) => s.status === "running" || s.status === "asking");
  const compactText =
    listening ??
    retryStatus ??
    (controlling
      ? activeStep
        ? `ກຳລັງເຮັດ: ${activeStep.summary}`
        : "ກຳລັງຄວບຄຸມໜ້າຈໍ…"
      : busy
        ? activeStep
          ? `${activeStep.summary} (${elapsed}s)`
          : `ກຳລັງຕອບ… ${elapsed}s`
        : watchScreen
          ? "ກຳລັງເບິ່ງໜ້າຈໍ"
          : "Black Cat ພ້ອມແລ້ວ");

  if (compact) {
    return (
      <div className="chat compact" data-hit>
        <div className="chat-compact-bar" role="status">
          <span className={`status-dock-dot ${busy || controlling || watchScreen ? "live" : ""}`} aria-hidden />
          <span className="chat-compact-text" title={compactText}>
            {compactText}
          </span>
          {(busy || controlling) && (
            <button type="button" className="chat-btn stop" onClick={() => tools.stop()} aria-label="ຢຸດ" title="ຢຸດການເຮັດວຽກ (Esc)">
              <Glyph name="stop" size={14} />
            </button>
          )}
          <button type="button" className="chat-btn" onClick={() => setCompact(false)} aria-label="ຂະຫຍາຍກ່ອງລົມ" title="ຂະຫຍາຍກ່ອງລົມ">
            <Glyph name="expand" size={15} />
          </button>
          <button type="button" className="chat-btn" onClick={onClose} aria-label="ປິດກ່ອງລົມ" title="ປິດ">
            <Glyph name="close" size={15} />
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className={`chat ${attach.dragging ? "dropping" : ""}`} data-hit>
      {showChats && (
        <ChatList
          current={chatId}
          busy={busy}
          refresh={replies}
          onOpen={openChat}
          onDelete={deleteChat}
          onClose={() => setShowChats(false)}
        />
      )}
      {showSent && (
        <SentList
          turns={turns}
          openKey={openKey}
          onPick={setOpenKey}
          onUnqueue={unqueue}
          onReply={replyToTurn}
          onReuse={reuseTurn}
          onDelete={deleteTurn}
          onClose={() => setShowSent(false)}
        />
      )}
      <ReplyBubble
        turn={turns.find((t) => t.key === openKey)}
        liveSteps={steps.map(({ summary, status, detail }) => ({ summary, status, detail }))}
        liveWorks={liveWorks}
        elapsed={elapsed}
        streaming={streaming}
        onError={setNotice}
        onReply={replyToTurn}
      />
      {bubble && <div className={`bubble note ${listening ? "listening" : ""}`}>{bubble}</div>}
      {overBudget && !busy && (
        <OverBudget
          inline
          spent={overBudget.spent}
          limit={overBudget.limit}
          onYes={() => switchAndRetry(overBudget.text, true)}
          onNo={() => setOverBudget(null)}
        />
      )}
      {suggest && !busy && !overBudget && (
        <button type="button" className="mode-suggest" onClick={() => switchAndRetry(suggest)}>
          <span className="mode-dot high" aria-hidden /> ສະຫຼັບເປັນໂມດລະດັບສູງ ແລ້ວເຮັດຕໍ່
        </button>
      )}
      <StatusDock
        busy={busy}
        watchScreen={watchScreen}
        onStopWatch={() => setWatchScreen(false)}
        onResumeChat={resumeChat}
        onCreateSkill={(s: SkillSuggestion) =>
          enqueue(
            `ຊ່ວຍສະຫຼຸບຂັ້ນຕອນວຽກທີ່ຂ້ອຍເຮັດຊໍ້າ ${s.count} ຄັ້ງນີ້ (${s.signature}) ແລ້ວສ້າງເປັນ Skill ບັນທຶກໄວ້ໃຊ້ງານຕໍ່ດ້ວຍ install_skill ໃຫ້ແດ່.\nຕົວຢ່າງຄຳສັ່ງ: ${s.sample_prompt}\nຂັ້ນຕອນຫຼ້າສຸດ: ${s.steps_summary}`,
          )
        }
        onError={setNotice}
      />
      <Outgoing
        replyTo={replyTo}
        onUnreply={() => setReplyTo(null)}
        pics={pics}
        onRemovePic={(id) => setPics((all) => all.filter((x) => x.id !== id))}
        docs={docs}
        onRemoveDoc={(path) => setDocs((all) => all.filter((x) => x.path !== path))}
        videos={videos}
        onRemoveVideo={(id) => setVideos((all) => all.filter((x) => x.id !== id))}
        dragging={attach.dragging}
      />
      <form className="chat-row" onSubmit={submit}>
        <textarea
          ref={inputRef}
          rows={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") return onClose();
            // Enter sends, Shift+Enter starts a new line (not while an IME is composing).
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            }
          }}
          onPaste={(e) => {
            const items = Array.from(e.clipboardData.items);
            const imgFiles = items
              .filter((i) => i.type.startsWith("image/"))
              .map((i) => i.getAsFile())
              .filter((f): f is File => !!f);
            const vidFiles = items
              .filter((i) => i.type.startsWith("video/"))
              .map((i) => i.getAsFile())
              .filter((f): f is File => !!f);
            if (imgFiles.length || vidFiles.length) {
              e.preventDefault();
              if (imgFiles.length) attach.addPictures(imgFiles);
              if (vidFiles.length) attach.addVideoBlobs(vidFiles);
            }
          }}
          placeholder={
            videos.length
              ? "ຖາມກ່ຽວກັບວິດີໂອ…"
              : docs.some((d) => d.isFolder)
                ? "ຖາມກ່ຽວກັບໂຟນເດີ / ໂປຣເຈັກ…"
                : docs.length
                  ? "ຖາມກ່ຽວກັບໄຟລ໌…"
                  : pics.length
                    ? "ຖາມກ່ຽວກັບຮູບ…"
                    : busy
                      ? "ພິມຕໍ່ໄດ້ເລີຍ, ສົ່ງເອງເມື່ອນາງຕອບແລ້ວ…"
                      : "ລົມກັບ Black Cat…"
          }
        />
        <div className="chat-tools">
          <ModeButton refresh={replies} disabled={busy} />
          <button
            type="button"
            className={`chat-btn ${watchScreen ? "watching" : ""}`}
            onClick={() => setWatchScreen((w) => !w)}
            aria-pressed={watchScreen}
            aria-label="ເບິ່ງໜ້າຈໍ"
            title={watchScreen ? "ກຳລັງເບິ່ງໜ້າຈໍ: ກົດເພື່ອປິດ (ຫຼື ກົດ Ctrl+Alt+P)" : "ເປີດໃຫ້ Black Cat ເບິ່ງໜ້າຈໍປັດຈຸບັນອັດຕະໂນມັດຕອນຖາມ"}
          >
            <Glyph name="eye" />
          </button>
          <button
            type="button"
            className="chat-btn"
            disabled={pics.length >= MAX_PICS && docs.length >= MAX_DOCS && videos.length >= MAX_VIDEOS}
            onClick={() => attach.pick()}
            aria-label="ແນບໄຟລ໌, ຮູບ ຫຼື ວິດີໂອ"
            title="ແນບຮູບ, ວິດີໂອ (MP4, WebM, MOV…) ຫຼື ເອກະສານ: PDF, Word, Excel, PowerPoint, ໄຟລ໌ຂໍ້ຄວາມ (ລາກມາວາງ ຫຼື ວາງດ້ວຍ Ctrl+V ກໍໄດ້)"
          >
            <Glyph name="attach" />
          </button>
          <button
            type="button"
            className="chat-btn"
            disabled={docs.length >= MAX_DOCS}
            onClick={() => attach.pickFolder()}
            aria-label="ແນບໂຟນເດີ"
            title="ແນບໂຟນເດີ / ໂປຣເຈັກ (ສົ່ງສະເພາະໂຄງສ້າງໂຟນເດີ ຫຼື ລາກໂຟນເດີມາວາງກໍໄດ້)"
          >
            <Glyph name="folder" />
          </button>
          <button
            type="button"
            className={`chat-btn ${showChats ? "pinned" : ""}`}
            onClick={() => setShowChats((s) => !s)}
            aria-pressed={showChats}
            aria-label="ລາຍການບົດສົນທະນາ"
            title={showChats ? "ເຊື່ອງລາຍການບົດສົນທະນາ" : "ເປີດລາຍການບົດສົນທະນາ: ເປີດ, ລົບ, ແຊັດໃໝ່"}
          >
            <Glyph name="chats" />
          </button>
          <button
            type="button"
            className={`chat-btn ${showSent ? "pinned" : ""}`}
            onClick={() => setShowSent((s) => !s)}
            aria-pressed={showSent}
            aria-label="ລາຍການຂໍ້ຄວາມທີ່ສົ່ງ"
            title={showSent ? "ເຊື່ອງລາຍການຂໍ້ຄວາມທີ່ສົ່ງ" : "ເປີດລາຍການຂໍ້ຄວາມທີ່ສົ່ງ: ກົດຂໍ້ຄວາມເພື່ອເບິ່ງຄຳຕອບ"}
          >
            <Glyph name="list" />
          </button>
          <span className="chat-tools-gap">{waiting > 0 && <span className="chat-waiting">ລໍສົ່ງ {waiting}</span>}</span>
          <button
            type="button"
            className={`chat-btn ${phase === "listening" ? "on" : ""}`}
            disabled={busy}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              voice.pttStart();
            }}
            onPointerUp={() => voice.pttStop()}
            onPointerCancel={() => voice.pttStop()}
            aria-label="Hold to talk"
            title="ກົດຄ້າງໄວ້ເພື່ອເວົ້າ"
          >
            <Glyph name="mic" />
          </button>
          {busy && (
            <button type="button" className="chat-btn stop" onClick={() => tools.stop()} aria-label="ຢຸດ" title="ຢຸດການເຮັດວຽກ (Esc)">
              <Glyph name="stop" />
            </button>
          )}
          <button
            type="submit"
            className={sendable ? "chat-btn send ready" : "chat-btn send"}
            disabled={!sendable}
            aria-label="ສົ່ງ"
            title={busy ? "ສົ່ງ (ລໍຄິວ: ສົ່ງເອງເມື່ອນາງຕອບແລ້ວ)" : "ສົ່ງ (Enter) · ແຖວໃໝ່: Shift+Enter"}
          >
            <Glyph name="send" />
          </button>
          <button type="button" className="chat-btn" onClick={() => setCompact(true)} aria-label="ຫຍໍ້ກ່ອງລົມ" title="ຫຍໍ້ເຫຼືອ 1 ແຖວ (Compact Mode)">
            <Glyph name="collapse" />
          </button>
          <button type="button" className="chat-btn" onClick={onClose} aria-label="ປິດກ່ອງລົມ" title="ປິດ">
            <Glyph name="close" />
          </button>
        </div>
      </form>
    </div>
  );
}
