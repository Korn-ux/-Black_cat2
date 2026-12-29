import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./news.css";

interface Source {
  name: string;
  url: string;
  topic: string;
  enabled: boolean;
}

const TOPICS: { id: string; label: string }[] = [
  { id: "lao", label: "ລາວ" },
  { id: "world", label: "ໂລກ" },
  { id: "cars", label: "ລົດຍົນ" },
  { id: "tech", label: "ເທັກໂນໂລຊີ" },
  { id: "other", label: "ອື່ນໆ" },
];

const topicLabel = (id: string) => TOPICS.find((t) => t.id === id)?.label ?? id;

/** Settings → ຂ່າວ: the RSS feeds Black Cat reads when asked for the news. */
export function NewsPanel() {
  const [list, setList] = useState<Source[]>([]);
  const [draft, setDraft] = useState<Source>({ name: "", url: "", topic: "lao", enabled: true });
  const [status, setStatus] = useState<string | null>(null);
  const [testing, setTesting] = useState<string | null>(null);

  useEffect(() => {
    invoke<Source[]>("news_get").then(setList).catch(() => setList([]));
  }, []);

  async function save(next: Source[], done?: string) {
    try {
      await invoke("news_save", { sources: next });
      setList(next);
      if (done) setStatus(done);
    } catch (e) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(e)}`);
    }
  }

  async function test(url: string) {
    setTesting(url);
    setStatus("ກຳລັງລອງ…");
    try {
      setStatus(`ໃຊ້ໄດ້ ✓ ${await invoke<string>("news_test", { url })}`);
    } catch (e) {
      setStatus(`ໃຊ້ບໍ່ໄດ້: ${String(e)}`);
    } finally {
      setTesting(null);
    }
  }

  function add(e: React.FormEvent) {
    e.preventDefault();
    const url = draft.url.trim();
    if (!url) return;
    if (list.some((s) => s.url === url)) {
      setStatus("ມີແຫຼ່ງນີ້ແລ້ວ");
      return;
    }
    const name = draft.name.trim() || new URL(url).hostname.replace(/^www\./, "");
    save([...list, { ...draft, name, url }], `ເພີ່ມ “${name}” ແລ້ວ`).then(() => setDraft({ ...draft, name: "", url: "" }));
  }

  async function restore() {
    const d = await invoke<Source[]>("news_defaults");
    save(d, "ກັບຄືນລາຍການເລີ່ມຕົ້ນແລ້ວ");
  }

  const update = (i: number, patch: Partial<Source>) => save(list.map((s, j) => (j === i ? { ...s, ...patch } : s)));

  return (
    <div className="settings news">
      <div className="settings-head">
        <strong>ຂ່າວ</strong>
      </div>
      <div className="muted">
        ແຫຼ່ງຂ່າວ (RSS) ທີ່ Black Cat ອ່ານເມື່ອເຈົ້າຖາມ “ມີຂ່າວຫຍັງແດ່”. ລາວສະຫຼຸບ ແລະ ບອກແຫຼ່ງທຸກຄັ້ງ.
      </div>

      <ul className="feed-list">
        {list.map((s, i) => (
          <li key={s.url}>
            <label className="check">
              <input type="checkbox" checked={s.enabled} onChange={(e) => update(i, { enabled: e.target.checked })} aria-label={`ເປີດ ${s.name}`} />
              <span className="feed-text">
                <span className="feed-name">{s.name}</span>
                <span className="muted feed-url">{s.url}</span>
              </span>
            </label>
            <select value={s.topic} onChange={(e) => update(i, { topic: e.target.value })} aria-label={`ໝວດຂອງ ${s.name}`}>
              {TOPICS.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.label}
                </option>
              ))}
            </select>
            <button type="button" className="text-btn" onClick={() => test(s.url)} disabled={testing !== null}>
              ລອງ
            </button>
            <button type="button" className="text-btn" onClick={() => save(list.filter((_, j) => j !== i), `ລຶບ “${s.name}” ແລ້ວ`)}>
              ລຶບ
            </button>
          </li>
        ))}
        {list.length === 0 && <li className="muted">ຍັງບໍ່ມີແຫຼ່ງຂ່າວ</li>}
      </ul>

      <form className="feed-add" onSubmit={add}>
        <input className="fa-name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} placeholder="ຊື່ (ບໍ່ໃສ່ກໍໄດ້)" aria-label="ຊື່ແຫຼ່ງຂ່າວ" />
        <input
          className="fa-url"
          value={draft.url}
          onChange={(e) => setDraft({ ...draft, url: e.target.value })}
          placeholder="https://…/feed"
          type="url"
          required
          spellCheck={false}
          aria-label="ລິ້ງ RSS"
        />
        <select className="fa-topic" value={draft.topic} onChange={(e) => setDraft({ ...draft, topic: e.target.value })} aria-label="ໝວດ">
          {TOPICS.map((t) => (
            <option key={t.id} value={t.id}>
              {topicLabel(t.id)}
            </option>
          ))}
        </select>
        <button type="button" className="secondary fa-test" onClick={() => draft.url.trim() && test(draft.url.trim())} disabled={testing !== null}>
          ລອງ
        </button>
        <button type="submit" className="primary fa-add">
          ເພີ່ມ
        </button>
      </form>

      {status && <div className="status">{status}</div>}

      <div className="row">
        <button type="button" className="text-btn" onClick={restore}>
          ກັບຄືນລາຍການເລີ່ມຕົ້ນ
        </button>
        <span />
      </div>
    </div>
  );
}
