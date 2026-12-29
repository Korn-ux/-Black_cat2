import { describe, expect, it } from "vitest";
import { voiceErrorText } from "./voice";

describe("Lao voice errors", () => {
  it("say why and that Lao stays as text", () => {
    for (const kind of ["offline", "bad_key", "quota", "rate_limited", "model", "busy", "region_blocked", "weird"]) {
      const t = voiceErrorText({ kind: "lao_voice", detail: kind });
      expect(t).toContain("ສະແດງເປັນຂໍ້ຄວາມ");
    }
    expect(voiceErrorText({ kind: "lao_voice", detail: "offline" })).toContain("ເນັດ");
    expect(voiceErrorText({ kind: "lao_voice", detail: "bad_key" })).toContain("ສະໝອງ");
  });

  it("say why Gemini couldn't hear and that the local model is used", () => {
    for (const kind of ["offline", "bad_key", "quota", "rate_limited", "busy", "region_blocked", "weird"]) {
      expect(voiceErrorText({ kind: "lao_asr", detail: kind })).toContain("ໂມເດວໃນເຄື່ອງ");
    }
    expect(voiceErrorText({ kind: "lao_asr", detail: "quota" })).toContain("quota");
  });
});
