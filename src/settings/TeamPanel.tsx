import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  appSettings,
  type BrainOverride,
  type CustomAgent,
  type ProviderStatus,
  type TeamConfig,
  type ToolsMode,
} from "./api";
import { AgentBrainPicker } from "./AgentBrainPicker";
import { Group, Row } from "./Group";

const BUILTINS: { id: string; label: string; role: string; defaultTools: ToolsMode }[] = [
  { id: "dev", label: "ທີມ dev", role: "ຂຽນໂຄ້ດ, ເວັບໄຊ, ສະຖາປັດຕະຍະກຳລະບົບ", defaultTools: "balanced" },
  { id: "design", label: "ທີມອອກແບບ", role: "UI/UX, ແຜນວາດ SVG (ວາງໃນ Figma ໄດ້)", defaultTools: "research" },
  { id: "creative", label: "ທີມສ້າງສັນ", role: "ບົດລະຄອນ, ນິຍາຍ, ເພງ, ເນື້ອຫາສ້າງສັນ", defaultTools: "research" },
  { id: "research", label: "ທີມຄົ້ນຄວ້າ", role: "ຄົ້ນຂໍ້ມູນຂ່າວ, ເວັບໄຊ, ບັນທຶກຄວາມຮູ້", defaultTools: "research" },
  { id: "test", label: "ທີມທົດສອບ", role: "QA ກວດໂຄ້ດ, ລັນ test, ກວດ API", defaultTools: "balanced" },
];

const EMPTY: CustomAgent = {
  id: "",
  label: "",
  role: "",
  craft: "",
  default_section: "documents",
  brain: null,
  tools_mode: "research",
};

/** Manage Black Cat's built-in and custom multi-model specialist sub-agents. */
export function TeamPanel() {
  const [agents, setAgents] = useState<CustomAgent[]>([]);
  const [config, setConfig] = useState<TeamConfig>({ builtins: {}, devil: null });
  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [form, setForm] = useState<CustomAgent>(EMPTY);
  const [editing, setEditing] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    appSettings.customAgentsList().then(setAgents).catch(() => {});
    appSettings.teamConfigGet().then(setConfig).catch(() => {});
    appSettings.teamProvidersStatus().then(setProviders).catch(() => {});
    const offCustom = listen<CustomAgent[]>("custom-agents-changed", (e) => setAgents(e.payload));
    const offCfg = listen<TeamConfig>("team-config-changed", (e) => setConfig(e.payload));
    return () => {
      offCustom.then((f) => f());
      offCfg.then((f) => f());
    };
  }, []);

  async function updateTeamConfig(next: TeamConfig) {
    setStatus(null);
    setConfig(next);
    try {
      const saved = await appSettings.teamConfigSave(next);
      setConfig(saved);
      setStatus("ບັນທຶກໂມເດວທີມແລ້ວ ✓");
    } catch (err) {
      setStatus(String(err));
    }
  }

  function setBuiltinBrain(id: string, brain: BrainOverride | null, defaultTools: ToolsMode) {
    const cur = config.builtins[id] ?? { brain: null, tools_mode: defaultTools };
    updateTeamConfig({
      ...config,
      builtins: { ...config.builtins, [id]: { ...cur, brain } },
    });
  }

  function setBuiltinTools(id: string, tools_mode: ToolsMode) {
    const cur = config.builtins[id] ?? { brain: null, tools_mode };
    updateTeamConfig({
      ...config,
      builtins: { ...config.builtins, [id]: { ...cur, tools_mode } },
    });
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    setStatus(null);
    try {
      const next = await appSettings.customAgentSave(form);
      setAgents(next);
      setForm(EMPTY);
      setEditing(false);
      setStatus("ບັນທຶກທີມເອເຈັ້ນແລ້ວ ✓");
    } catch (err) {
      setStatus(String(err));
    }
  }

  async function remove(id: string) {
    setStatus(null);
    try {
      setAgents(await appSettings.customAgentDelete(id));
      if (form.id === id) {
        setForm(EMPTY);
        setEditing(false);
      }
      setStatus(`ລຶບທີມ ${id} ແລ້ວ`);
    } catch (err) {
      setStatus(String(err));
    }
  }

  return (
    <div className="settings">
      <div className="settings-head">
        <strong>ທີມ AI ຫຼາຍໂມເດວ (OpenBot-style)</strong>
      </div>

      <Group
        title="ທີມຫຼັກ ແລະ ຜູ້ກວດຄຸນນະພາບ (ກຳນົດ Model ແຍກໄດ້)"
        note="ແຕ່ລະບົດບາດສາມາດໃຊ້ໂມເດວຕ່າງກັນ (ເຊັ່ນ GPT, Claude, Gemini, Ollama) ແລະ ສາມາດບອກ Black Cat ໃນແຊັດໃຫ້ປັບໃຫ້ໄດ້ນຳ."
      >
        {BUILTINS.map((b, i) => {
          const entry = config.builtins[b.id] ?? { brain: null, tools_mode: b.defaultTools };
          return (
            <Row key={b.id} div={i > 0} wide label={`${b.label} (${b.id})`} hint={b.role}>
              <AgentBrainPicker
                compact
                value={entry.brain}
                providers={providers}
                onChange={(brain) => setBuiltinBrain(b.id, brain, b.defaultTools)}
                toolsMode={entry.tools_mode}
                onToolsModeChange={(tm) => setBuiltinTools(b.id, tm)}
              />
            </Row>
          );
        })}
        <Row div wide label="agent-devil (ຜູ້ກວດ)" hint="ກວດຄຸນນະພາບວຽກຂອງທຸກທີມກ່ອນຂໍບັນທຶກ">
          <AgentBrainPicker
            compact
            value={config.devil}
            providers={providers}
            onChange={(devil) => updateTeamConfig({ ...config, devil })}
          />
        </Row>
      </Group>

      <Group title={`ທີມທີ່ສ້າງເອງ (${agents.length})`}>
        {agents.length === 0 && (
          <Row label="ຍັງບໍ່ມີທີມທີ່ສ້າງເອງ" hint="ສ້າງໄດ້ດ້ານລຸ່ມ ຫຼື ບອກ Black Cat ໃນແຊັດໃຫ້ສ້າງທີມໃໝ່ໃຫ້ໄດ້ເລີຍ." />
        )}
        {agents.map((a, i) => {
          const modelLabel = a.brain ? `${a.brain.provider}/${a.brain.model}` : "ສະໝອງຫຼັກຂອງ Black Cat";
          const modeLabel = a.tools_mode === "balanced" ? "ປານກາງ" : "ຄົ້ນຄວ້າ";
          return (
            <Row
              key={a.id}
              div={i > 0}
              label={`${a.label} (${a.id})`}
              hint={`${a.role} · ໂມເດວ: ${modelLabel} · ສິດ: ${modeLabel} · ໝວດ: ${a.default_section}`}
            >
              <span className="row">
                <button
                  type="button"
                  className="text-btn"
                  onClick={() => {
                    setForm({ ...EMPTY, ...a, brain: a.brain ?? null, tools_mode: a.tools_mode ?? "research" });
                    setEditing(true);
                    setStatus(null);
                  }}
                >
                  ແກ້ໄຂ
                </button>
                <button type="button" className="text-btn" onClick={() => remove(a.id)}>
                  ລຶບ
                </button>
              </span>
            </Row>
          );
        })}
      </Group>

      <form onSubmit={save}>
        <Group title={editing ? `ແກ້ໄຂທີມ: ${form.id}` : "ເພີ່ມທີມເອເຈັ້ນໃໝ່"}>
          <Row stack label="ລະຫັດທີມ (ID)" hint="ພາສາອັງກິດສັ້ນໆ ເຊັ່ນ marketing, translator, finance">
            <input
              value={form.id}
              disabled={editing}
              onChange={(e) => setForm({ ...form, id: e.target.value })}
              placeholder="marketing"
              spellCheck={false}
            />
          </Row>
          <Row div stack label="ຊື່ສະແດງ (Label)">
            <input
              value={form.label}
              onChange={(e) => setForm({ ...form, label: e.target.value })}
              placeholder="ທີມການຕະຫຼາດ"
            />
          </Row>
          <Row div stack label="ບົດບາດ (Role)">
            <input
              value={form.role}
              onChange={(e) => setForm({ ...form, role: e.target.value })}
              placeholder="ຜູ້ຊ່ຽວຊານການຕະຫຼາດ ແລະ ຂຽນຄອນເທັນ"
            />
          </Row>
          <Row div stack label="ຄຳສັ່ງ ແລະ ມາດຕະຖານການເຮັດວຽກ (Craft)">
            <textarea
              rows={3}
              value={form.craft}
              onChange={(e) => setForm({ ...form, craft: e.target.value })}
              placeholder="ຂຽນແຜນການຕະຫຼາດເປັນພາສາລາວ ຊັດເຈນ, ມີຕົວເລກ KPI ແລະ ຂັ້ນຕອນລົງມື…"
            />
          </Row>
          <Row div stack label="ໂມເດວ ແລະ ສິດເຄື່ອງມື (Model & Tools)" hint="ປານກາງ: ອ່ານ-ຂຽນໄຟລ໌ ແລະ test ໂປຣເຈັກໄດ້ໂດຍມີບັດຂໍອະນຸຍາດ">
            <AgentBrainPicker
              value={form.brain ?? null}
              providers={providers}
              onChange={(brain) => setForm({ ...form, brain })}
              toolsMode={form.tools_mode ?? "research"}
              onToolsModeChange={(tools_mode) => setForm({ ...form, tools_mode })}
            />
          </Row>
          <Row div label="ໝວດບັນທຶກເລີ່ມຕົ້ນ">
            <select
              value={form.default_section}
              onChange={(e) => setForm({ ...form, default_section: e.target.value as CustomAgent["default_section"] })}
            >
              <option value="documents">ເອກະສານ (documents)</option>
              <option value="notes">ບັນທຶກ (notes)</option>
              <option value="creative">ງານສ້າງສັນ (creative)</option>
              <option value="cars">ລົດຍົນ (cars)</option>
            </select>
          </Row>
        </Group>

        {status && <div className="status">{status}</div>}

        <div className="row">
          {editing ? (
            <button
              type="button"
              className="text-btn"
              onClick={() => {
                setForm(EMPTY);
                setEditing(false);
                setStatus(null);
              }}
            >
              ຍົກເລີກການແກ້ໄຂ
            </button>
          ) : (
            <span />
          )}
          <button type="submit" className="primary">
            {editing ? "ບັນທຶກການແກ້ໄຂ" : "ສ້າງທີມໃໝ່"}
          </button>
        </div>
      </form>
    </div>
  );
}
