import { useEffect, useState } from "react";
import { brain, presetOf } from "../ai/brain";
import type { BrainOverride, ProviderStatus, ToolsMode } from "./api";

interface Props {
  value: BrainOverride | null;
  providers: ProviderStatus[];
  onChange: (next: BrainOverride | null) => void;
  toolsMode?: ToolsMode;
  onToolsModeChange?: (mode: ToolsMode) => void;
  compact?: boolean;
}

/** Per-agent provider + model picker (with optional balanced/research tools selector). */
export function AgentBrainPicker({ value, providers, onChange, toolsMode, onToolsModeChange, compact }: Props) {
  const [models, setModels] = useState<string[]>([]);
  const [typingModel, setTypingModel] = useState(false);

  const selectedProvider = value?.provider ?? "";

  useEffect(() => {
    if (!selectedProvider) {
      setModels([]);
      setTypingModel(false);
      return;
    }
    const p = presetOf(selectedProvider);
    const info = providers.find((x) => x.provider === selectedProvider);
    const base_url = value?.base_url || info?.base_url || p.baseUrl;
    const fallback = p.fallbackModels ?? (info?.default_model ? [info.default_model] : ["default"]);
    setModels(fallback);
    if (base_url) {
      brain
        .listModels({ provider: selectedProvider, base_url, model: value?.model || p.defaultModel || "default", share_apps: false }, "")
        .then((list) => {
          if (list.length) setModels(list);
        })
        .catch(() => {});
    }
  }, [selectedProvider, providers]);

  function handleProviderChange(pid: string) {
    if (!pid) {
      onChange(null);
      return;
    }
    const info = providers.find((p) => p.provider === pid);
    const preset = presetOf(pid);
    const base_url = info?.base_url || preset.baseUrl;
    const model = info?.default_model || preset.defaultModel || "default";
    onChange({ provider: pid, base_url, model });
    setTypingModel(false);
  }

  const currentModel = value?.model ?? "";
  const inList = !currentModel || models.includes(currentModel);

  return (
    <div style={{ display: "flex", flexWrap: "wrap", gap: "6px", alignItems: "center", justifyContent: compact ? "flex-end" : "flex-start" }}>
      <select
        aria-label="Provider"
        value={selectedProvider}
        onChange={(e) => handleProviderChange(e.target.value)}
        style={{ maxWidth: compact ? "165px" : "220px" }}
      >
        <option value="">ໃຊ້ສະໝອງຫຼັກຂອງ Black Cat</option>
        {providers.map((p) => (
          <option key={p.provider} value={p.provider}>
            {p.ready ? "✓ " : "○ "}
            {p.label}
          </option>
        ))}
      </select>

      {selectedProvider &&
        (typingModel || !inList ? (
          <span style={{ display: "inline-flex", gap: "4px", alignItems: "center" }}>
            <input
              type="text"
              value={currentModel}
              onChange={(e) => value && onChange({ ...value, model: e.target.value })}
              placeholder="ຊື່ model…"
              spellCheck={false}
              style={{ width: compact ? "150px" : "200px" }}
            />
            {models.length > 0 && (
              <button type="button" className="text-btn" onClick={() => setTypingModel(false)}>
                ເລືອກ
              </button>
            )}
          </span>
        ) : (
          <select
            aria-label="Model"
            value={currentModel}
            onChange={(e) => {
              if (e.target.value === "__custom__") {
                setTypingModel(true);
              } else if (value) {
                onChange({ ...value, model: e.target.value });
              }
            }}
            style={{ maxWidth: compact ? "175px" : "240px" }}
          >
            {models.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
            <option value="__custom__">ພິມຊື່ model ເອງ…</option>
          </select>
        ))}

      {toolsMode && onToolsModeChange && (
        <select
          aria-label="ສິດເຄື່ອງມື"
          value={toolsMode}
          onChange={(e) => onToolsModeChange(e.target.value as ToolsMode)}
          title="research = ອ່ານຂ່າວ/ເວັບ/ບັນທຶກ; balanced = ອ່ານ-ຂຽນໄຟລ໌ ແລະ test ໂປຣເຈັກໄດ້ (ຜ່ານບັດຂໍອະນຸຍາດ)"
        >
          <option value="research">ຄົ້ນຄວ້າ (Research)</option>
          <option value="balanced">ປານກາງ (Balanced)</option>
        </select>
      )}
    </div>
  );
}
