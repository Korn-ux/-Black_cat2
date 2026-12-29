import { useEffect, useState } from "react";
import { appSettings, type AuditView } from "./api";
import { Group, Row } from "./Group";

/** Weekly Audit & Self-Evolution panel: role success rates, Reflexion playbooks, and recent eval runs. */
export function AuditPanel() {
  const [data, setData] = useState<AuditView | null>(null);
  const [agentId, setAgentId] = useState("*");
  const [kind, setKind] = useState<"do" | "dont">("dont");
  const [rule, setRule] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  function refresh() {
    appSettings
      .evolutionAudit()
      .then(setData)
      .catch((err) => setStatus(String(err)));
  }

  useEffect(() => {
    refresh();
  }, []);

  async function addPlaybook(e: React.FormEvent) {
    e.preventDefault();
    if (!rule.trim()) return;
    setStatus(null);
    try {
      const next = await appSettings.evolutionPlaybookAdd(agentId, kind, rule.trim());
      setData(next);
      setRule("");
      setStatus("ເພີ່ມ Playbook ແລ້ວ ✓");
    } catch (err) {
      setStatus(String(err));
    }
  }

  async function togglePlaybook(id: number, enabled: boolean) {
    try {
      setData(await appSettings.evolutionPlaybookToggle(id, enabled));
    } catch (err) {
      setStatus(String(err));
    }
  }

  async function deletePlaybook(id: number) {
    try {
      setData(await appSettings.evolutionPlaybookDelete(id));
      setStatus("ລຶບ Playbook ແລ້ວ");
    } catch (err) {
      setStatus(String(err));
    }
  }

  return (
    <div className="panel">
      <header className="panel-head">
        <div>
          <h2>Audit & Playbooks</h2>
          <p className="muted">
            ຕິດຕາມຄຸນນະພາບແຕ່ລະທີມ (Success Rate) ແລະ ຈັດການບົດຮຽນ Playbook ທີ່ລະບົບ Reflexion ກັ່ນຕອງມາຈາກ agent-devil
          </p>
        </div>
        <button type="button" className="btn-ghost" onClick={refresh}>
          ໂຫຼດໃໝ່
        </button>
      </header>

      {status && (
        <div className="notice" role="status">
          {status}
        </div>
      )}

      <Group title="ຄະແນນສຸຂະພາບແຕ່ລະທີມ (Role Registry)">
        {!data || data.stats.length === 0 ? (
          <Row label="ຍັງບໍ່ມີປະຫວັດງານທີມ" hint="ເມື່ອສັ່ງງານທີມ AI ແລ້ວ, ຄະແນນ Success Rate ແລະ ຈຳນວນຮອບແກ້ຈະສະແດງທີ່ນີ້">
            <span className="muted">—</span>
          </Row>
        ) : (
          data.stats.map((s) => (
            <Row
              key={s.agent_id}
              label={`agent-${s.agent_id}${s.needs_attention ? " ⚠️ ຄວນປັບປຸງ" : ""}`}
              hint={`ຜ່ານ ${s.passed_runs}/${s.total_runs} ງານ · ແກ້ສະເລ່ຍ ${s.avg_fixes} ຮອບ`}
            >
              <strong>{s.success_rate.toFixed(1)}%</strong>
            </Row>
          ))
        )}
      </Group>

      <Group title="Playbooks (ບົດຮຽນ Do / Avoid)">
        <form onSubmit={addPlaybook} style={{ display: "flex", gap: 6, flexWrap: "wrap", padding: "8px 12px" }}>
          <select value={agentId} onChange={(e) => setAgentId(e.target.value)} aria-label="ເລືອກທີມ">
            <option value="*">ທຸກທີມ (*)</option>
            <option value="dev">dev</option>
            <option value="design">design</option>
            <option value="creative">creative</option>
            <option value="research">research</option>
            <option value="test">test</option>
          </select>
          <select value={kind} onChange={(e) => setKind(e.target.value as "do" | "dont")} aria-label="ປະເພດກົດ">
            <option value="dont">AVOID (ຫ້າມເຮັດ)</option>
            <option value="do">DO (ຄວນເຮັດ)</option>
          </select>
          <input
            type="text"
            value={rule}
            onChange={(e) => setRule(e.target.value)}
            placeholder="ເພີ່ມກົດ Playbook ດ້ວຍຕົນເອງ..."
            style={{ flex: 1, minWidth: 180 }}
          />
          <button type="submit" className="btn-primary">
            ເພີ່ມ
          </button>
        </form>

        {!data || data.playbooks.length === 0 ? (
          <Row label="ຍັງບໍ່ມີ Playbook" hint="ເມື່ອ agent-devil ຈັບຂໍ້ຜິດພາດແລ້ວແກ້ຜ່ານ, ບົດຮຽນຈະຖືກບັນທຶກອັດຕະໂນມັດ">
            <span className="muted">—</span>
          </Row>
        ) : (
          data.playbooks.map((p) => (
            <Row
              key={p.id}
              label={`[${p.kind === "do" ? "DO" : "AVOID"}] ${p.rule}`}
              hint={`agent-${p.agent_id} · ຈາກ: ${p.source_title || "Manual"} · ໃຊ້ແລ້ວ ${p.hits} ຄັ້ງ`}
            >
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <button type="button" className="btn-ghost" onClick={() => togglePlaybook(p.id, !p.enabled)}>
                  {p.enabled ? "ເປີດຢູ່" : "ປິດໄວ້"}
                </button>
                <button type="button" className="btn-ghost" onClick={() => deletePlaybook(p.id)}>
                  ລຶບ
                </button>
              </div>
            </Row>
          ))
        )}
      </Group>

      <Group title="ຜົນ Eval ຫຼ້າສຸດ">
        {!data || data.recent_evals.length === 0 ? (
          <Row label="ຍັງບໍ່ມີລາຍການ" hint="ປະຫວັດການກວດງານຂອງ agent-devil ຈະສະແດງທີ່ນີ້">
            <span className="muted">—</span>
          </Row>
        ) : (
          data.recent_evals.slice(0, 12).map((ev) => (
            <Row
              key={ev.id}
              label={`${ev.passed ? "✅" : "⚠️"} ${ev.title}`}
              hint={`agent-${ev.agent_id} · ແກ້ ${ev.fixes} ຮອບ${ev.problems_left.length ? ` · ຄ້າງ ${ev.problems_left.length} ຈຸດ` : ""}`}
            >
              <span className="muted">{new Date(ev.ts * 1000).toLocaleDateString()}</span>
            </Row>
          ))
        )}
      </Group>
    </div>
  );
}
