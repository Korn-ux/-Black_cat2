import { useEffect, useRef, useState } from "react";
import {
  PRESETS,
  SUBSCRIPTION_PRESETS,
  brain,
  defaultSettings,
  errorKind,
  errorText,
  presetOf,
  rememberModel,
  rememberedModel,
  type Caps,
  type Settings,
  type Tier,
} from "../ai/brain";
import { baseUrlProblem } from "./baseUrl";
import "./base-url.css";
import "./mode.css";
import { BudgetField } from "./BudgetField";
import { PlanAccount } from "./PlanAccount";
import { Group, More, Row } from "../settings/Group";
import { Icon } from "../settings/noir";

interface Props {
  /** After saving, with what the saved model can do. */
  onSaved: (caps: Caps) => void;
  /** Omitted when embedded in the settings window. */
  onClose?: () => void;
  /** Hide the memories link (onboarding). */
  compact?: boolean;
  /** Provider to start from when nothing is saved yet. */
  initialProvider?: string;
}

/** The provider list, in three groups. */
const PROVIDER_GROUPS = [
  { label: "ແພັກເກັດລາຍເດືອນ (CLI)", presets: SUBSCRIPTION_PRESETS },
  { label: "Cloud API", presets: PRESETS.filter((p) => (p.group ?? "api") === "api") },
  { label: "AI ໃນເຄື່ອງ", presets: PRESETS.filter((p) => p.group === "local") },
];

/** Model list entry that switches to typing a name. */
const TYPE_OWN = "\u0000type";

/** Shown when the saved model can chat but not use tools. */
export const NO_TOOLS_WARNING =
  "⚠ model ນີ້ລົມໄດ້ ແຕ່ສັ່ງງານບໍ່ໄດ້ (ເປີດແອັບ, ອ່ານຂ່າວ, ບັນທຶກ). ແນະນຳ Google Gemini (ຟຣີ) ຫຼື qwen3 ໃນ Ollama.";

export function SettingsPanel({ onSaved, onClose, compact, initialProvider }: Props) {
  const [s, setS] = useState<Settings>(defaultSettings());
  const [key, setKey] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [models, setModels] = useState<string[]>([]);
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [testing, setTesting] = useState(false);
  const [filter, setFilter] = useState("");
  /** Typing a model name that is not in the loaded list. */
  const [typing, setTyping] = useState(false);
  /** Which mode's brain is being edited (starts on the currently active mode). */
  const [tier, setTier] = useState<Tier>("high");
  const [tierReady, setTierReady] = useState(Boolean(compact));
  /** Monotonic counter so slow listModels responses from an older provider never overwrite a newer selection. */
  const loadSeqRef = useRef(0);
  const preset = presetOf(s.provider);
  /** A monthly plan through its CLI: no URL, no key. */
  const plan = preset.group === "subscription";
  const urlProblem = plan ? null : baseUrlProblem(s.base_url, preset.baseUrl, preset.label);

  useEffect(() => {
    if (compact) return;
    brain
      .mode()
      .then((m) => setTier(m.plan ? "high" : m.mode))
      .catch(() => {})
      .finally(() => setTierReady(true));
  }, [compact]);

  /** Fill the model list by itself when it can: local servers, CLIs, or a stored key. */
  function autoLoad(next: Settings, keyStored: boolean) {
    const p = presetOf(next.provider);
    if (next.base_url && (!p.needsKey || keyStored)) {
      loadModels(next, true);
    } else if (p.fallbackModels?.length) {
      setModels(p.fallbackModels);
    }
  }

  useEffect(() => {
    if (!tierReady) return;
    const seq = ++loadSeqRef.current;
    setKey("");
    setModels([]);
    setFilter("");
    setTyping(false);
    setStatus(null);
    brain.getSettings(tier).then((v) => {
      if (loadSeqRef.current !== seq) return;
      if (v.settings) {
        setS(v.settings);
        setHasKey(v.has_key);
        autoLoad(v.settings, v.has_key);
      } else {
        const d = defaultSettings(initialProvider);
        const last = rememberedModel(d.provider);
        const init = last ? { ...d, model: last } : d;
        setS(init);
        brain.hasKey(d.provider).then((k) => {
          if (loadSeqRef.current !== seq) return;
          setHasKey(k);
          autoLoad(init, k);
        });
      }
    });
  }, [tier, tierReady]);

  function pickProvider(id: string) {
    const seq = ++loadSeqRef.current;
    const base = defaultSettings(id);
    const last = rememberedModel(id);
    const next = { ...base, model: last ?? base.model, share_apps: s.share_apps };
    const p = presetOf(id);
    setS(next);
    setKey("");
    setModels(p.fallbackModels ?? []);
    setFilter("");
    setTyping(false);
    setStatus(null);
    brain.hasKey(id).then((k) => {
      if (loadSeqRef.current !== seq) return;
      setHasKey(k);
      autoLoad(next, k);
    });
  }

  /** `quiet`: an automatic load that says nothing when it can't list models,
   *  except that a local server (Ollama, LM Studio) isn't running: an empty list
   *  with no word looks like a bug. */
  async function loadModels(from: Settings = s, quiet = false) {
    const seq = ++loadSeqRef.current;
    setLoading(true);
    if (!quiet) setStatus(null);
    const fallback = presetOf(from.provider).fallbackModels ?? [];
    try {
      const list = await brain.listModels(from, key);
      if (loadSeqRef.current !== seq) return;
      const finalList = list.length ? list : fallback;
      setModels(finalList);
      setFilter("");
      if (finalList.length) {
        setS((cur) => (cur.provider === from.provider && !cur.model.trim() ? { ...cur, model: finalList[0] } : cur));
      }
      if (!quiet) setStatus(list.length ? `ພົບ ${list.length} model` : "ບໍ່ພົບ model ເລີຍ");
    } catch (err) {
      if (loadSeqRef.current !== seq) return;
      setModels(fallback);
      if (!quiet || errorKind(err) === "local_server_down") setStatus(errorText(err));
    } finally {
      if (loadSeqRef.current === seq) setLoading(false);
    }
  }

  const shown = filter.trim() ? models.filter((m) => m.toLowerCase().includes(filter.trim().toLowerCase())) : models;

  async function test() {
    setTesting(true);
    setStatus("ກຳລັງທົດສອບ…");
    try {
      const hi = await brain.test({ ...s, base_url: s.base_url.trim(), model: s.model.trim() }, key);
      setStatus(`✓ ໃຊ້ໄດ້! ລາວຕອບວ່າ: “${hi}”`);
    } catch (err) {
      setStatus(`✕ ${errorText(err)}`);
    } finally {
      setTesting(false);
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!s.base_url.trim() || !s.model.trim()) {
      setStatus("ໃສ່ URL ແລະ model ກ່ອນເດີ້");
      return;
    }
    if (preset.needsKey && !hasKey && !key.trim()) {
      setStatus("provider ນີ້ຕ້ອງມີ API key 🔑");
      return;
    }
    try {
      const cleanModel = s.model.trim();
      await brain.saveSettings({ ...s, base_url: s.base_url.trim(), model: cleanModel }, key, tier);
      rememberModel(s.provider, cleanModel);
      const caps = await brain.caps();
      setStatus(caps.tools === false ? NO_TOOLS_WARNING : "ບັນທຶກ ແລະ ນຳໃຊ້ທັນທີແລ້ວ ✓");
      onSaved(caps);
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function forget() {
    await brain.forgetKey(s.provider);
    setHasKey(false);
    setStatus("ລຶບ key ອອກຈາກ keychain ແລ້ວ");
  }

  const keyRow = (
    <Row
      div
      stack
      label={
        <>
          API key {!preset.needsKey && <span className="muted">(ບໍ່ຈຳເປັນ)</span>}
        </>
      }
      hint="ເກັບໃນ Windows Credential Manager, ບໍ່ຢູ່ໃນໄຟລ໌."
    >
      <input
        type="password"
        value={key}
        onChange={(e) => setKey(e.target.value)}
        placeholder={hasKey ? "•••• ເກັບໄວ້ແລ້ວ" : preset.needsKey ? "ວາງ key ໃສ່ນີ້" : ""}
        spellCheck={false}
        aria-label="API key"
      />
      {hasKey && (
        <button type="button" className="text-btn" onClick={forget}>
          ລຶບ
        </button>
      )}
    </Row>
  );

  const modelRow = (
    <Row div stack label="Model" hint={models.length ? undefined : "ພິມຊື່ model, ຫຼື ກົດໂຫຼດລາຍຊື່."}>
      {models.length > 15 && (
        <input
          className="model-filter"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder={`ຄົ້ນຫາໃນ ${models.length} model`}
          spellCheck={false}
          aria-label="ຄົ້ນຫາ model"
        />
      )}
      {models.length > 0 && (
        /* Every model, not only those matching the typed name (a datalist hides the rest). */
        <select
          value={typing ? TYPE_OWN : shown.includes(s.model) ? s.model : ""}
          onChange={(e) => {
            const v = e.target.value;
            setTyping(v === TYPE_OWN);
            if (v && v !== TYPE_OWN) setS({ ...s, model: v });
          }}
          aria-label="ເລືອກ model"
        >
          <option value="">{shown.includes(s.model) ? "" : `ເລືອກ (${shown.length})`}</option>
          {shown.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
          <option value={TYPE_OWN}>ພິມຊື່ເອງ…</option>
        </select>
      )}
      {(models.length === 0 || typing || !shown.includes(s.model)) && (
        <input
          value={s.model}
          onChange={(e) => setS({ ...s, model: e.target.value })}
          placeholder={preset.modelHint}
          spellCheck={false}
          aria-label="ຊື່ model (ພິມເອງໄດ້)"
        />
      )}
      <button type="button" className="icon-btn" onClick={() => loadModels()} disabled={loading} aria-label="ໂຫຼດລາຍຊື່ model" title="ໂຫຼດລາຍຊື່ model">
        {loading ? "…" : <Icon name="refresh" size={15} />}
      </button>
    </Row>
  );

  return (
    <form className="settings" data-hit onSubmit={save} onKeyDown={(e) => e.key === "Escape" && onClose?.()}>
      <div className="settings-head">
        <strong>ສະໝອງ (AI)</strong>
        {onClose && (
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close settings">
            ×
          </button>
        )}
      </div>

      {!compact && !plan && (
        <div className="tier-bar">
          <div className="tabs tier-pick" role="tablist" aria-label="ຕັ້ງ model ຂອງໂມດໃດ">
            {(["normal", "high"] as const).map((t) => (
              <button key={t} type="button" role="tab" aria-selected={tier === t} onClick={() => setTier(t)}>
                <span className={`mode-dot ${t}`} aria-hidden /> {t === "normal" ? "ໂມດປົກກະຕິ" : "ໂມດລະດັບສູງ"}
              </button>
            ))}
          </div>
          <p className="n-intro">
            {tier === "normal"
              ? "ໃຊ້ປະຈຳ: model ຖືກ ຫຼື ຟຣີ, tool ພື້ນຖານ, ປະຫວັດ 10 ຂໍ້ຄວາມ."
              : "ງານຍາກ: model ເກັ່ງ, tool ທຸກຢ່າງ (ໜ້າຈໍ, ໄຟລ໌). ຈ່າຍຫຼາຍກວ່າ."}{" "}
            ສະຫຼັບໂມດໄດ້ໃນກ່ອງລົມ ຫຼື ເມນູ tray.
          </p>
        </div>
      )}

      <Group title="ຜູ້ໃຫ້ບໍລິການ">
        <Row
          wide
          label="ໃຊ້ AI ຈາກ"
          hint={
            plan
              ? "ໃຊ້ແພັກເກັດລາຍເດືອນທີ່ມີ: ບໍ່ຕ້ອງມີ API key, ບໍ່ມີໂມດ, ບໍ່ນັບງົບ. ຕອບຊ້າກວ່າ API ປະມານ 5–10 ວິ."
              : undefined
          }
        >
          <select value={s.provider} onChange={(e) => pickProvider(e.target.value)}>
            {PROVIDER_GROUPS.map((g) => (
              <optgroup key={g.label} label={g.label}>
                {g.presets.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.label}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </Row>
        {plan ? <PlanAccount provider={s.provider} /> : keyRow}
        {modelRow}
        {!plan && (
          <More open={!!urlProblem}>
            <Row stack label="Base URL" hint="ທີ່ຢູ່ຂອງ server AI. ເລືອກຜູ້ໃຫ້ບໍລິການແລ້ວມັນຕື່ມໃຫ້ເອງ, ປົກກະຕິບໍ່ຕ້ອງແກ້.">
              <input
                value={s.base_url}
                onChange={(e) => setS({ ...s, base_url: e.target.value })}
                placeholder="https://…/v1"
                spellCheck={false}
              />
            </Row>
            {urlProblem && (
              <div className="n-sub warn" role="status">
                <Icon name="warn" size={14} />
                {urlProblem.text}
                {urlProblem.fix && (
                  <>
                    {" "}
                    <button type="button" className="link" onClick={() => setS({ ...s, base_url: urlProblem.fix! })}>
                      ໃຊ້ {urlProblem.fix}
                    </button>
                  </>
                )}
              </div>
            )}
          </More>
        )}
      </Group>

      <Group title="ຄວາມເປັນສ່ວນຕົວ">
        <Row label="ບອກ AI ວ່າເປີດແອັບຫຍັງຢູ່" hint="ສົ່ງສະເພາະຊື່ແອັບ, ບໍ່ສົ່ງເນື້ອຫາ.">
          <input type="checkbox" checked={s.share_apps} onChange={(e) => setS({ ...s, share_apps: e.target.checked })} />
        </Row>
      </Group>

      {!compact && !plan && tier === "high" && (
        <Group title="ງົບໂມດລະດັບສູງ">
          <BudgetField />
        </Group>
      )}

      {/* Above the Save row: that row must stay the last child to stay pinned. */}
      {status && <div className="status">{status}</div>}

      <div className="row">
        {compact ? (
          <span />
        ) : (
          <span className="row">
            <button type="button" className="text-btn" onClick={() => brain.openMemories()}>
              ແກ້ memories.md
            </button>
            <button type="button" className="text-btn" onClick={() => brain.openPersonality()}>
              ແກ້ບຸກຄະລິກ
            </button>
          </span>
        )}
        <span className="row">
          <button type="button" className="secondary" onClick={test} disabled={testing || !s.model.trim()}>
            {testing ? "…" : "ທົດສອບ"}
          </button>
          <button type="submit" className="primary">
            ບັນທຶກ
          </button>
        </span>
      </div>
    </form>
  );
}
