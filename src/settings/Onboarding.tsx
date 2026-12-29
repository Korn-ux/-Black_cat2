import { useEffect, useState } from "react";
import { emitTo } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { brain, errorText, localTimeString } from "../ai/brain";
import { openUrl } from "@tauri-apps/plugin-opener";
import { NO_TOOLS_WARNING, SettingsPanel } from "../chat/SettingsPanel";
import { voice, type VoiceSettings } from "../voice/voice";
import { MicTest } from "./MicTest";
import { appSettings } from "./api";
import { Icon } from "./noir";
import "./onboarding.css";

const STEPS = ["ເລືອກສະໝອງ", "ທົດສອບໄມ", "ລົມຄຳທຳອິດ"] as const;

/** First run: pick a brain → check the mic → say hello. No files to edit. */
export function Onboarding({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(0);
  const [voiceSettings, setVoiceSettings] = useState<VoiceSettings | null>(null);
  const [hello, setHello] = useState("ສະບາຍດີ Black Cat! ຂ້ອຍຊື່ ");
  const [chatOnly, setChatOnly] = useState(false);
  const [reply, setReply] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    voice.get().then((v) => setVoiceSettings(v.settings));
  }, []);

  async function saveMic(mic: string) {
    if (!voiceSettings) return;
    const next = { ...voiceSettings, mic };
    setVoiceSettings(next);
    await voice.save(next).catch(() => {});
  }

  async function sayHello(e: React.FormEvent) {
    e.preventDefault();
    if (!hello.trim() || sending) return;
    setSending(true);
    setError(null);
    try {
      const r = await brain.send(hello.trim(), localTimeString());
      setReply(r.text || "…");
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSending(false);
    }
  }

  async function finish() {
    await appSettings.finishOnboarding();
    onDone();
    await emitTo("main", "tray-action", "chat");
    await getCurrentWindow().hide();
  }

  return (
    <div className="onboarding">
      <ol className="stepper" aria-label="ຂັ້ນຕອນ">
        {STEPS.map((label, i) => (
          <li key={label} className={i === step ? "current" : i < step ? "done" : ""} aria-current={i === step ? "step" : undefined}>
            <span className="num">{i < step ? <Icon name="check" size={12} /> : i + 1}</span>
            <span>{label}</span>
          </li>
        ))}
      </ol>

      {step === 0 && (
        <section>
          <h2>ສະບາຍດີ! ມາຕັ້ງຄ່າ Black Cat ກັນ 👋</h2>
          <p className="muted">
            ລາວຕ້ອງການ "ສະໝອງ" (AI) ເພື່ອລົມ ແລະ ເຮັດວຽກໃຫ້ເຈົ້າ. <b>ແນະນຳ: Google Antigravity (CLI)</b> — ໃຊ້ບັນຊີ Google
            ທີ່ login ໄວ້ແລ້ວ, ບໍ່ຕ້ອງໃສ່ API key. ຫຼື ເລືອກ <b>Google Gemini (AI Studio)</b>{" "}
            <button type="button" className="text-btn inline" onClick={() => openUrl("https://aistudio.google.com/apikey")}>
              ເອົາ API key ຟຣີ ↗
            </button>
          </p>
          <p className="muted">
            ບໍ່ຢາກໃຊ້ເນັດ? ເລືອກ <b>Ollama (ໃນເຄື່ອງ)</b> (ຕ້ອງຕິດຕັ້ງ Ollama ກ່ອນ). ກົດ login/ເລືອກ model → <b>ທົດສອບ</b> → <b>ບັນທຶກ</b>.
          </p>
          <SettingsPanel compact initialProvider="antigravity" onSaved={(caps) => (caps.tools === false ? setChatOnly(true) : setStep(1))} />
          {chatOnly && (
            <div className="status warn-box">
              <div>{NO_TOOLS_WARNING}</div>
              <div className="row">
                <button type="button" className="text-btn" onClick={() => setChatOnly(false)}>
                  ປ່ຽນ model
                </button>
                <button
                  type="button"
                  className="secondary"
                  onClick={() => {
                    setChatOnly(false);
                    setStep(1);
                  }}
                >
                  ຕໍ່ໄປ (ລົມຢ່າງດຽວ)
                </button>
              </div>
            </div>
          )}
        </section>
      )}

      {step === 1 && (
        <section>
          <h2>ທົດສອບໄມໂຄຣໂຟນ 🎙</h2>
          <p className="muted">
            ເລືອກໄມ ແລ້ວກົດທົດສອບ ແລະ ເວົ້າຫຍັງກໍໄດ້. ຕໍ່ໄປກົດ <kbd>{voiceSettings?.shortcut || "Ctrl+Alt+Space"}</kbd> ຄ້າງໄວ້ເພື່ອເວົ້າກັບລາວ.
            ບໍ່ມີໄມ? ຂ້າມໄດ້ — ພິມລົມກໍໄດ້.
          </p>
          {voiceSettings && <MicTest mic={voiceSettings.mic} onMic={saveMic} />}
          <div className="row nav">
            <button type="button" className="text-btn" onClick={() => setStep(0)}>
              ← ກັບຄືນ
            </button>
            <button type="button" className="primary" onClick={() => setStep(2)}>
              ຕໍ່ໄປ →
            </button>
          </div>
        </section>
      )}

      {step === 2 && (
        <section>
          <h2>ທັກທາຍລາວເລີຍ 💬</h2>
          <p className="muted">ບອກຊື່ເຈົ້ານຳ: Black Cat ຈະຈື່ໄວ້ ແລະ ເອີ້ນຕາມຊື່. ລາວເປັນໝູ່ສະໜິດທີ່ປາກຮ້າຍໜ້ອຍໜຶ່ງ, ແຕ່ໃຈດີ 😏</p>
          <form className="row" onSubmit={sayHello}>
            <input value={hello} onChange={(e) => setHello(e.target.value)} disabled={sending} aria-label="ຂໍ້ຄວາມທຳອິດ" />
            <button type="submit" className="primary" disabled={sending}>
              {sending ? "…" : "ສົ່ງ"}
            </button>
          </form>
          {reply && <div className="bubble preview">{reply}</div>}
          {error && <div className="status">{error}</div>}
          <div className="row nav">
            <button type="button" className="text-btn" onClick={() => setStep(1)}>
              ← ກັບຄືນ
            </button>
            <button type="button" className="primary" onClick={finish} disabled={!reply && !error}>
              ສຳເລັດ 🎉
            </button>
          </div>
          {!reply && !error && <div className="muted">ສົ່ງຂໍ້ຄວາມທຳອິດກ່ອນ ຈຶ່ງກົດສຳເລັດໄດ້</div>}
        </section>
      )}

      <button type="button" className="text-btn skip" onClick={finish}>
        ຂ້າມການຕັ້ງຄ່າ
      </button>
    </div>
  );
}
