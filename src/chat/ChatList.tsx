import { useEffect, useState } from "react";
import { brain, type ChatInfo } from "../ai/brain";
import { Glyph } from "./glyphs";
import { chatWhen } from "./turns";

interface Props {
  /** The open chat (0 = a new one). */
  current: number;
  /** She is answering: switching waits until she's done. */
  busy: boolean;
  /** Changes after each reply, so the list picks up new and renamed chats. */
  refresh: number;
  onOpen: (id: number) => void;
  /** Resolves true when the chat is gone. */
  onDelete: (id: number) => Promise<boolean>;
  onClose: () => void;
}

/** Side menu left of the chat: saved chats, open one, start a new one,
 *  rename (✎, Enter saves, Esc leaves it), delete (asks first). */
export function ChatList({ current, busy, refresh, onOpen, onDelete, onClose }: Props) {
  const [chats, setChats] = useState<ChatInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The chat whose delete button was pressed (waiting for "yes"). */
  const [confirm, setConfirm] = useState<number | null>(null);
  /** The chat being renamed, and the name typed so far. */
  const [editing, setEditing] = useState<{ id: number; title: string } | null>(null);

  useEffect(() => {
    brain
      .chatList()
      .then((list) => {
        setChats(list);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, [refresh, current]);

  async function remove(id: number) {
    setConfirm(null);
    // Off the list only once it is really deleted.
    if (await onDelete(id)) setChats((all) => all?.filter((c) => c.id !== id) ?? null);
  }

  async function rename() {
    if (!editing) return;
    const { id, title } = editing;
    const old = chats?.find((c) => c.id === id)?.title;
    if (title.trim() === old) return setEditing(null);
    try {
      const saved = await brain.chatRename(id, title);
      setChats((all) => all?.map((c) => (c.id === id ? { ...c, title: saved } : c)) ?? null);
      setEditing(null);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  const wait = busy ? "ລໍໃຫ້ນາງຕອບແລ້ວກ່ອນ" : undefined;
  return (
    <section className="chat-list chat-side" data-hit aria-label="ບົດສົນທະນາ">
      <header>
        <h2>ບົດສົນທະນາ</h2>
        <button type="button" className="chat-side-x" onClick={onClose} aria-label="ປິດລາຍການບົດສົນທະນາ" title="ປິດ">
          <Glyph name="close" size={12} />
        </button>
      </header>
      <button type="button" className="chat-new" onClick={() => onOpen(0)} disabled={busy || current === 0} title={wait}>
        <Glyph name="plus" size={14} /> ແຊັດໃໝ່
      </button>
      {error && <p className="chat-list-empty">{chats ? error : `ເປີດລາຍການບໍ່ໄດ້: ${error}`}</p>}
      {chats && !chats.length && <p className="chat-list-empty">ຍັງບໍ່ມີບົດສົນທະນາທີ່ບັນທຶກໄວ້</p>}
      {chats && chats.length > 0 && (
        <ul>
          {chats.map((c) =>
            confirm === c.id ? (
              <li key={c.id} className="chat-item confirm">
                <span className="chat-item-ask">ລົບ “{c.title}”?</span>
                <span className="chat-item-btns">
                  <button type="button" className="chat-item-no" onClick={() => setConfirm(null)} autoFocus>
                    ບໍ່
                  </button>
                  <button
                    type="button"
                    className="chat-item-yes"
                    onClick={() => void remove(c.id)}
                    disabled={busy && c.id === current}
                    title={busy && c.id === current ? wait : undefined}
                  >
                    ລົບ
                  </button>
                </span>
              </li>
            ) : editing?.id === c.id ? (
              <li key={c.id} className={`chat-item editing ${c.id === current ? "current" : ""}`}>
                <input
                  className="chat-item-name"
                  value={editing.title}
                  maxLength={120}
                  autoFocus
                  onFocus={(e) => e.currentTarget.select()}
                  onChange={(e) => setEditing({ id: c.id, title: e.currentTarget.value })}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void rename();
                    } else if (e.key === "Escape") {
                      e.preventDefault();
                      e.stopPropagation();
                      setEditing(null);
                      setError(null);
                    }
                  }}
                  aria-label="ຊື່ໃໝ່ຂອງບົດສົນທະນາ"
                  title="Enter: ບັນທຶກ · Esc: ຍົກເລີກ"
                />
                <button type="button" className="chat-item-del" onClick={() => void rename()} aria-label="ບັນທຶກຊື່" title="ບັນທຶກ (Enter)">
                  <Glyph name="check" size={14} />
                </button>
              </li>
            ) : (
              <li key={c.id} className={`chat-item ${c.id === current ? "current" : ""}`}>
                <button
                  type="button"
                  className="chat-item-open"
                  onClick={() => c.id !== current && onOpen(c.id)}
                  onDoubleClick={() => setEditing({ id: c.id, title: c.title })}
                  disabled={busy && c.id !== current}
                  aria-current={c.id === current}
                  title={wait ?? `${c.title}\n(ກົດສອງເທື່ອເພື່ອປ່ຽນຊື່)`}
                >
                  <span className="chat-item-title">{c.title}</span>
                  <span className="chat-item-when">{chatWhen(c.updated_at)}</span>
                </button>
                <button
                  type="button"
                  className="chat-item-del"
                  onClick={() => {
                    setConfirm(null);
                    setEditing({ id: c.id, title: c.title });
                  }}
                  aria-label={`ປ່ຽນຊື່ ${c.title}`}
                  title="ປ່ຽນຊື່"
                >
                  <Glyph name="edit" size={13} />
                </button>
                <button
                  type="button"
                  className="chat-item-del"
                  onClick={() => {
                    setEditing(null);
                    setConfirm(c.id);
                  }}
                  disabled={busy && c.id === current}
                  aria-label={`ລົບ ${c.title}`}
                  title="ລົບ"
                >
                  <Glyph name="trash" size={14} />
                </button>
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}
