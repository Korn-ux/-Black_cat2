import { useEffect, useState } from "react";
import { voice, type MicCheck } from "../voice/voice";
import { Row } from "./Group";
import { Icon } from "./noir";

/** Microphone picker plus a 3-second "say something" check. */
export function MicTest({ mic, onMic }: { mic: string; onMic: (name: string) => void }) {
  const [mics, setMics] = useState<string[]>([]);
  const [result, setResult] = useState<MicCheck | null>(null);
  const [state, setState] = useState<"idle" | "recording" | "error">("idle");
  const [error, setError] = useState("");

  useEffect(() => {
    voice.mics().then(setMics).catch(() => setMics([]));
  }, []);

  async function check() {
    setResult(null);
    setState("recording");
    try {
      setResult(await voice.micCheck(mic, 3));
      setState("idle");
    } catch (err) {
      setError(String(err));
      setState("error");
    }
  }

  return (
    <>
      <Row wide label="ໄມໂຄຣໂຟນ">
        <select value={mic} onChange={(e) => onMic(e.target.value)}>
          <option value="">ຄ່າເລີ່ມຕົ້ນຂອງ Windows</option>
          {mics.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </select>
      </Row>
      <Row div label="ທົດສອບໄມ" hint={state === "recording" ? "ເວົ້າຫຍັງກໍໄດ້… (3 ວິ)" : "ອັດ 3 ວິ ແລ້ວບອກວ່າໄດ້ຍິນບໍ."}>
        <button type="button" className="secondary" onClick={check} disabled={state === "recording"}>
          <Icon name="mic" size={14} />
          {state === "recording" ? "ກຳລັງຟັງ…" : "ທົດສອບ"}
        </button>
      </Row>
      {result && (
        <div className="n-sub mic-result" role="status">
          <div className="meter" aria-label={`ລະດັບສຽງ ${Math.round(result.peak * 100)}%`}>
            <div style={{ width: `${Math.round(result.peak * 100)}%` }} />
          </div>
          {result.heard ? "ໄດ້ຍິນແລ້ວ" : "ບໍ່ໄດ້ຍິນຫຍັງເລີຍ: ກວດວ່າໄມເປີດຢູ່ ຫຼື ເລືອກໄມອື່ນ"}
          {result.text && <div>ລາວໄດ້ຍິນວ່າ: “{result.text}”</div>}
          {result.heard && !result.text && <div className="muted">ດາວໂຫຼດໂມເດວຟັງສຽງ ເພື່ອໃຫ້ລາວເຂົ້າໃຈຄຳເວົ້າ.</div>}
        </div>
      )}
      {state === "error" && (
        <div className="n-sub warn" role="status">
          <Icon name="warn" size={14} />
          ເປີດໄມບໍ່ໄດ້: {error}
        </div>
      )}
    </>
  );
}
