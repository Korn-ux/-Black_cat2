import { describe, expect, it } from "vitest";
import type { Step } from "../tools/tools";
import { stepsSummary, thinkingText } from "./progress";

const step = (status: Step["status"], summary = "ເປີດ YouTube"): Step => ({ step: 1, call_id: "c", tool: "t", summary, status, detail: "" });

describe("thinking text", () => {
  it("counts seconds while the model thinks", () => {
    expect(thinkingText(0, [])).toBe("ກຳລັງຄິດ…");
    expect(thinkingText(7, [])).toBe("ກຳລັງຄິດ… 7 ວິ");
    expect(thinkingText(25, [])).toContain("ຄິດດົນ");
  });

  it("names the step that is running or waiting for Allow", () => {
    expect(thinkingText(3, [step("done", "ອ່ານຂ່າວ"), step("running")])).toBe("ກຳລັງເປີດ YouTube…");
    expect(thinkingText(3, [step("asking", "ອ່ານໄຟລ໌")])).toBe("ລໍເຈົ້າອະນຸຍາດ: ອ່ານໄຟລ໌");
    expect(thinkingText(4, [step("done")])).toBe("ກຳລັງຄິດຂັ້ນຕໍ່ໄປ… 4 ວິ");
  });
});

describe("steps summary", () => {
  it("says how many steps and how many failed", () => {
    expect(stepsSummary([step("done"), step("done")])).toBe("ເຮັດໄປ 2 ຂັ້ນ");
    expect(stepsSummary([step("done"), step("error"), step("denied")])).toBe("ເຮັດໄປ 3 ຂັ້ນ · ບໍ່ສຳເລັດ 2");
  });
});
