import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  GEMINI_TTS_MODELS,
  GEMINI_VOICES,
  formatMB,
  voice,
  type DownloadProgress,
  type ModelView,
  type VoiceSettings,
  type VoiceView,
} from "../voice/voice";
import { MicTest } from "../settings/MicTest";
import { Group, More, Row } from "../settings/Group";
import { Icon } from "../settings/noir";

interface Props {
  /** Omitted when embedded in the settings window. */
  onClose?: () => void;
}

const TEST_LINE = "Hi! I'm Black Cat. Nice to meet you.";
const TEST_LINE_LAO = "ສະບາຍດີ! ຂ້ອຍແມ່ນ Black Cat ເອງ, ຍິນດີທີ່ໄດ້ລົມກັນເດີ້.";

export function VoicePanel({ onClose }: Props) {
  const [view, setView] = useState<VoiceView | null>(null);
  const [s, setS] = useState<VoiceSettings | null>(null);
  const [elevenKey, setElevenKey] = useState("");
  const [progress, setProgress] = useState<Record<string, DownloadProgress>>({});
  const [status, setStatus] = useState<string | null>(null);

  const refresh = () =>
    voice.get().then((v) => {
      setView(v);
      setS((cur) => cur ?? v.settings);
    });

  useEffect(() => {
    refresh();
    const off = listen<DownloadProgress>("voice-download", ({ payload }) =>
      setProgress((p) => ({ ...p, [payload.id]: payload })),
    );
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (!view || !s) return null;

  async function download(m: ModelView) {
    setStatus(null);
    setProgress((p) => ({ ...p, [m.id]: { id: m.id, done: 0, total: m.size } }));
    try {
      await voice.download(m.id);
      setStatus(`ດາວໂຫຼດ ${m.label} ແລ້ວ ✓`);
    } catch (err) {
      setStatus(`ດາວໂຫຼດບໍ່ສຳເລັດ: ${String(err)}`);
    } finally {
      setProgress((p) => {
        const { [m.id]: _, ...rest } = p;
        return rest;
      });
      refresh();
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!s) return;
    try {
      await voice.save({ ...s, shortcut: s.shortcut.trim() }, elevenKey.trim());
      setElevenKey("");
      setStatus("ບັນທຶກແລ້ວ ✓");
      refresh();
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function test(line: string) {
    try {
      await voice.test(line);
      setStatus(null);
    } catch {
      setStatus("ບັນທຶກ ແລະ ດາວໂຫຼດສຽງກ່ອນ ຈຶ່ງລອງໄດ້");
    }
  }

  const asr = view.asr.find((m) => m.id === s.asr_model);
  const tts = view.tts.find((m) => m.id === s.tts_voice);
  const laoByGemini = s.lao_voice === "gemini" && view.has_gemini_key;

  return (
    <form className="settings" data-hit onSubmit={save} onKeyDown={(e) => e.key === "Escape" && onClose?.()}>
      <div className="settings-head">
        <strong>ສຽງ</strong>
        {onClose && (
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close voice settings">
            ×
          </button>
        )}
      </div>

      <Group title="ການຟັງ">
        <MicTest mic={s.mic} onMic={(mic) => setS({ ...s, mic })} />
        <Row label="ປຸ່ມກົດຄ້າງເພື່ອເວົ້າ">
          <input
            value={s.shortcut}
            onChange={(e) => setS({ ...s, shortcut: e.target.value })}
            placeholder="Ctrl+Alt+Space"
            spellCheck={false}
          />
        </Row>
        <Row
          wide
          label="ຟັງສຽງລາວດ້ວຍ"
          hint={
            s.lao_asr === "gemini"
              ? "ສຽງທີ່ເຈົ້າເວົ້າຖືກສົ່ງໄປ Google ເພື່ອແປງເປັນຂໍ້ຄວາມ (free tier ອາດໃຊ້ຂໍ້ມູນເພື່ອປັບປຸງບໍລິການ). ບໍ່ມີເນັດ ຫຼື Gemini ຫຍຸ້ງ: ໃຊ້ໂມເດວໃນເຄື່ອງແທນ."
              : "ໂມເດວໃນເຄື່ອງຂຽນພາສາລາວອອກມາເປັນອັກສອນໄທ ຫຼື ລາແຕັງ: ຟັງພາສາລາວໄດ້ບໍ່ດີ."
          }
        >
          <select value={s.lao_asr} onChange={(e) => setS({ ...s, lao_asr: e.target.value })}>
            <option value="gemini">Gemini (cloud, ເຂົ້າໃຈລາວ)</option>
            <option value="">ໂມເດວໃນເຄື່ອງເທົ່ານັ້ນ</option>
          </select>
        </Row>
        {s.lao_asr === "gemini" && !view.has_gemini_key && (
          <p className="n-sub warn">
            <Icon name="warn" size={14} />
            ຍັງບໍ່ມີ key Gemini: ໃສ່ໃນໜ້າ ສະໝອງ (ເລືອກ Google Gemini). ກ່ອນນັ້ນໃຊ້ໂມເດວໃນເຄື່ອງ.
          </p>
        )}
        <Row wide label="ໂມເດວໃນເຄື່ອງ" hint="ບໍ່ຕ້ອງໃຊ້ເນັດ. ໃຊ້ເມື່ອປິດ Gemini ຫຼື Gemini ໃຊ້ບໍ່ໄດ້.">
          <select value={s.asr_model} onChange={(e) => setS({ ...s, asr_model: e.target.value })}>
            {view.asr.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </Row>
        {asr && <ModelStatus m={asr} progress={progress[asr.id]} onDownload={download} />}
      </Group>

      <Group title="ການເວົ້າ">
        <Row label="ອ່ານຄຳຕອບອອກສຽງ">
          <input type="checkbox" checked={s.speak} onChange={(e) => setS({ ...s, speak: e.target.checked })} />
        </Row>
        <Row wide label="ສຽງເວົ້າ">
          <select value={s.tts_voice} onChange={(e) => setS({ ...s, tts_voice: e.target.value })}>
            {view.tts.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
            <option value="elevenlabs">ElevenLabs (cloud, ຕ້ອງມີ key)</option>
            <option value="">ບໍ່ເວົ້າ</option>
          </select>
        </Row>
        {tts && <ModelStatus m={tts} progress={progress[tts.id]} onDownload={download} />}
        {tts && !laoByGemini && !tts.langs.includes("lo") && !tts.langs.includes("*") && (
          <p className="n-sub">ສຽງນີ້ອ່ານພາສາລາວບໍ່ໄດ້: ປະໂຫຍກລາວຈະສະແດງເປັນຂໍ້ຄວາມຢ່າງດຽວ.</p>
        )}
        {s.tts_voice === "elevenlabs" && (
          <>
            <Row div stack label="ElevenLabs API key">
              <input
                type="password"
                value={elevenKey}
                onChange={(e) => setElevenKey(e.target.value)}
                placeholder={view.has_eleven_key ? "•••• ເກັບໄວ້ແລ້ວ" : "ວາງ key ໃສ່ນີ້"}
                spellCheck={false}
                aria-label="ElevenLabs API key"
              />
              {view.has_eleven_key && (
                <button type="button" className="text-btn" onClick={() => voice.forgetElevenKey().then(refresh)}>
                  ລຶບ
                </button>
              )}
            </Row>
            <Row label="Voice ID">
              <input value={s.eleven_voice_id} onChange={(e) => setS({ ...s, eleven_voice_id: e.target.value })} spellCheck={false} />
            </Row>
          </>
        )}
        <Row stack label={`ຄວາມດັງ: ${Math.round(s.volume * 100)}%`}>
          <input
            type="range"
            min={0}
            max={1}
            step={0.05}
            value={s.volume}
            onChange={(e) => setS({ ...s, volume: Number(e.target.value) })}
            aria-label="ຄວາມດັງ"
          />
        </Row>
        {tts && (
          <More>
            <Row label="ສຽງທີ" hint="ເລກຂອງຜູ້ເວົ້າໃນໂມເດວ.">
              <input type="number" min={0} value={s.speaker} onChange={(e) => setS({ ...s, speaker: Number(e.target.value) || 0 })} />
            </Row>
            <Row label="ຄວາມໄວ" hint="0.5 ຫາ 2, ປົກກະຕິ 1.">
              <input
                type="number"
                min={0.5}
                max={2}
                step={0.1}
                value={s.speed}
                onChange={(e) => setS({ ...s, speed: Number(e.target.value) || 1 })}
              />
            </Row>
          </More>
        )}
      </Group>

      <Group
        title="ສຽງພາສາລາວ"
        note={
          s.lao_voice === "gemini"
            ? "ປະໂຫຍກລາວຖືກສົ່ງໄປ Google ເພື່ອເຮັດເປັນສຽງ (free tier ອາດໃຊ້ຂໍ້ມູນເພື່ອປັບປຸງບໍລິການ). ບໍ່ມີເນັດ: ສະແດງເປັນຂໍ້ຄວາມ."
            : undefined
        }
      >
        <Row wide label="ອ່ານລາວດ້ວຍ">
          <select value={s.lao_voice} onChange={(e) => setS({ ...s, lao_voice: e.target.value })}>
            <option value="gemini">Gemini (cloud)</option>
            <option value="">ບໍ່ອ່ານ (ສະແດງເປັນຂໍ້ຄວາມ)</option>
          </select>
        </Row>
        {s.lao_voice === "gemini" && !view.has_gemini_key && (
          <p className="n-sub warn">
            <Icon name="warn" size={14} />
            ຍັງບໍ່ມີ key Gemini: ໃສ່ໃນໜ້າ ສະໝອງ (ເລືອກ Google Gemini). key ຟຣີ.
          </p>
        )}
        {s.lao_voice === "gemini" && (
          <>
            <Row wide label="ສຽງ">
              <select value={s.gemini_voice} onChange={(e) => setS({ ...s, gemini_voice: e.target.value })}>
                {GEMINI_VOICES.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.label}
                  </option>
                ))}
              </select>
            </Row>
            <Row wide label="Model">
              <select value={s.gemini_tts_model} onChange={(e) => setS({ ...s, gemini_tts_model: e.target.value })}>
                {GEMINI_TTS_MODELS.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.label}
                  </option>
                ))}
              </select>
            </Row>
          </>
        )}
      </Group>

      {status && <div className="status">{status}</div>}

      <div className="row">
        <span className="row">
          <button type="button" className="text-btn" onClick={() => test(TEST_LINE)}>
            <Icon name="speaker" size={14} />
            ລອງຟັງ
          </button>
          {laoByGemini && (
            <button type="button" className="text-btn" onClick={() => test(TEST_LINE_LAO)}>
              <Icon name="speaker" size={14} />
              ລອງສຽງລາວ
            </button>
          )}
        </span>
        <button type="submit" className="primary">
          ບັນທຶກ
        </button>
      </div>
    </form>
  );
}

function ModelStatus({
  m,
  progress,
  onDownload,
}: {
  m: ModelView;
  progress?: DownloadProgress;
  onDownload: (m: ModelView) => void;
}) {
  if (m.installed)
    return (
      <p className="n-sub">
        <Icon name="check" size={14} />
        ຢູ່ໃນເຄື່ອງແລ້ວ
      </p>
    );
  if (progress) {
    const pct = progress.total ? Math.floor((progress.done / progress.total) * 100) : 0;
    return (
      <div className="n-sub">
        <div className="progress" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
          <div style={{ width: `${pct}%` }} />
          <span>
            {formatMB(progress.done)} / {formatMB(progress.total)}
          </span>
        </div>
      </div>
    );
  }
  return (
    <div className="n-sub">
      <button type="button" className="secondary" onClick={() => onDownload(m)}>
        <Icon name="download" size={14} />
        ດາວໂຫຼດ ({formatMB(m.size)}, ຄັ້ງດຽວ)
      </button>
    </div>
  );
}
