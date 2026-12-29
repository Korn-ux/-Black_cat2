import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isSubscription } from "../ai/brain";

interface Limit {
  limit: number | null;
  remaining: number | null;
  reset_at: number | null;
}
interface UsageRow {
  ts: number;
  provider: string;
  model: string;
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  cost: number | null;
}
interface UsageView {
  provider: string | null;
  model: string | null;
  limits: { requests: Limit; tokens: Limit; seen_at: number } | null;
  rows: UsageRow[];
  credits: { total: number; used: number; remaining: number } | null;
}

const LOCAL = new Set(["ollama", "lmstudio"]);
const fmt = (n: number) => n.toLocaleString("en-US");
const usd = (n: number) => (n < 0.01 && n > 0 ? "<$0.01" : `$${n.toFixed(2)}`);

function untilText(at: number | null, now: number): string {
  if (!at) return "";
  const s = Math.max(0, at - now);
  if (s < 60) return `${s} ວິ`;
  if (s < 3600) return `${Math.ceil(s / 60)} ນາທີ`;
  if (s < 86400) return `${Math.floor(s / 3600)} ຊມ ${Math.ceil((s % 3600) / 60)} ນາທີ`;
  return `${Math.ceil(s / 86400)} ມື້`;
}

function LimitBar({ label, l, now }: { label: string; l: Limit; now: number }) {
  if (l.limit == null && l.remaining == null) return null;
  const pct = l.limit && l.remaining != null ? Math.max(0, Math.min(100, (l.remaining / l.limit) * 100)) : null;
  return (
    <div className="u-limit">
      <div className="u-limit-head">
        <span>{label}</span>
        <span className="u-num">
          ເຫຼືອ {l.remaining != null ? fmt(l.remaining) : "?"}
          {l.limit != null && ` / ${fmt(l.limit)}`}
        </span>
      </div>
      {pct != null && (
        <div className="meter" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
          <div style={{ width: `${pct}%` }} />
        </div>
      )}
      {l.reset_at && <div className="muted">ຣີເຊັດໃນ {untilText(l.reset_at, now)}</div>}
    </div>
  );
}

interface Totals {
  model: string;
  requests: number;
  input: number;
  output: number;
  cost: number | null;
}

function totals(rows: UsageRow[], since: number): Totals[] {
  const by = new Map<string, Totals>();
  for (const r of rows) {
    if (r.ts < since) continue;
    const t = by.get(r.model) ?? { model: r.model, requests: 0, input: 0, output: 0, cost: null };
    t.requests += 1;
    t.input += r.input + r.cache_read + r.cache_write;
    t.output += r.output;
    if (r.cost != null) t.cost = (t.cost ?? 0) + r.cost;
    by.set(r.model, t);
  }
  return [...by.values()].sort((a, b) => b.input + b.output - (a.input + a.output));
}

/** Settings → Usage: limits now, tokens today / this month, credits. */
export function UsagePanel() {
  const [view, setView] = useState<UsageView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Math.floor(Date.now() / 1000));

  // This month and today, in the user's own time zone.
  const { monthStart, dayStart } = useMemo(() => {
    const d = new Date();
    return {
      monthStart: Math.floor(new Date(d.getFullYear(), d.getMonth(), 1).getTime() / 1000),
      dayStart: Math.floor(new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() / 1000),
    };
  }, []);

  const load = () =>
    invoke<UsageView>("usage_get", { since: monthStart })
      .then((v) => {
        setView(v);
        setError(null);
      })
      .catch((e) => setError(String(e)));

  useEffect(() => {
    load();
    const id = window.setInterval(() => setNow(Math.floor(Date.now() / 1000)), 1000);
    return () => window.clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (error) return <div className="settings"><div className="status">ໂຫຼດບໍ່ໄດ້: {error}</div></div>;
  if (!view) return null;

  const today = totals(view.rows, dayStart);
  const month = totals(view.rows, monthStart);
  const local = view.provider ? LOCAL.has(view.provider) : false;

  return (
    <div className="settings usage">
      <div className="settings-head">
        <strong>ການໃຊ້ງານ</strong>
      </div>

      <section className="u-card">
        <div className="u-card-head">
          <span className="u-model">{view.model || "ຍັງບໍ່ໄດ້ເລືອກ model"}</span>
          <span className="muted">{view.provider}</span>
        </div>
        {local ? (
          <div className="muted">ລັນໃນເຄື່ອງ: ບໍ່ມີຂີດຈຳກັດ ແລະ ບໍ່ເສຍເງິນ.</div>
        ) : view.provider && isSubscription(view.provider) ? (
          <div className="muted">ແພັກເກັດລາຍເດືອນ: ບໍ່ເສຍຄ່າ API ຕໍ່ຄຳຂໍ, ແຕ່ແພັກເກັດມີຂີດຈຳກັດຂອງມັນເອງ (ເບິ່ງໃນເວັບຜູ້ໃຫ້ບໍລິການ).</div>
        ) : view.limits ? (
          <>
            <LimitBar label="ຄຳຂໍ (requests)" l={view.limits.requests} now={now} />
            <LimitBar label="Tokens" l={view.limits.tokens} now={now} />
            <div className="muted">ອັບເດດຈາກຄຳຕອບລ່າສຸດ: {new Date(view.limits.seen_at * 1000).toLocaleString("en-GB", { timeStyle: "short", dateStyle: "short" })}</div>
          </>
        ) : (
          <div className="muted">ຂີດຈຳກັດຈະຂຶ້ນຫຼັງຈາກລົມເທື່ອທຳອິດ (ອ່ານຈາກຄຳຕອບຂອງ server).</div>
        )}
        {view.credits && (
          <div className="u-credits">
            <span>ເງິນໃນບັນຊີ OpenRouter</span>
            <span className="u-num">
              ເຫຼືອ <b>{usd(view.credits.remaining)}</b> / {usd(view.credits.total)}
            </span>
          </div>
        )}
        {!local && !view.credits && view.provider && (
          <div className="muted">ຍອດເງິນຂອງ {view.provider} ເບິ່ງໄດ້ໃນເວັບໄຊຂອງເຂົາເທົ່ານັ້ນ (ບໍ່ມີ API ໃຫ້ອ່ານ).</div>
        )}
      </section>

      {[
        { title: "ມື້ນີ້", rows: today },
        { title: "ເດືອນນີ້", rows: month },
      ].map((g) => (
        <section key={g.title}>
          <div className="u-sub">{g.title}</div>
          {g.rows.length === 0 ? (
            <div className="muted">ຍັງບໍ່ໄດ້ໃຊ້</div>
          ) : (
            <table className="u-table">
              <thead>
                <tr>
                  <th>Model</th>
                  <th className="r">ຄັ້ງ</th>
                  <th className="r">ເຂົ້າ</th>
                  <th className="r">ອອກ</th>
                  <th className="r">ປະມານ</th>
                </tr>
              </thead>
              <tbody>
                {g.rows.map((t) => (
                  <tr key={t.model}>
                    <td className="u-m" title={t.model}>
                      {t.model}
                    </td>
                    <td className="r">{fmt(t.requests)}</td>
                    <td className="r">{fmt(t.input)}</td>
                    <td className="r">{fmt(t.output)}</td>
                    <td className="r">{t.cost != null ? usd(t.cost) : "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      ))}

      <div className="row">
        <span className="muted">ລາຄາເປັນການຄາດຄະເນ (Claude ເທົ່ານັ້ນ). Model ອື່ນສະແດງແຕ່ tokens.</span>
        <button type="button" className="secondary" onClick={load}>
          ໂຫຼດໃໝ່
        </button>
      </div>
    </div>
  );
}
