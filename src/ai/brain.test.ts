import { describe, expect, it } from "vitest";
import { errorText } from "./brain";

describe("errorText for quota and rate limits", () => {
  it("out of credit says switching model won't help", () => {
    const t = errorText({ kind: "quota", detail: "credit|gpt-5|You exceeded your current quota" });
    expect(t).toContain("ປ່ຽນ model ບໍ່ຊ່ວຍ");
    expect(t).toContain('"You exceeded your current quota"');
  });

  it("daily cap names the model and suggests another", () => {
    const t = errorText({ kind: "quota", detail: "daily|gemini-3-flash-preview|" });
    expect(t).toContain("gemini-3-flash-preview");
    expect(t).not.toContain("ຂໍ້ຄວາມຈາກຜູ້ໃຫ້ບໍລິການ");
  });

  it("keeps a provider message that holds '|'", () => {
    expect(errorText({ kind: "quota", detail: "unknown|m|a|b" })).toContain('"a|b"');
  });

  it("rate limit is not called out of money and gives the wait", () => {
    expect(errorText({ kind: "rate_limited", detail: 37 })).toContain("37 ວິນາທີ");
    expect(errorText({ kind: "rate_limited", detail: 432 })).toContain("8 ນາທີ");
    expect(errorText({ kind: "rate_limited", detail: 0 })).toContain("ບໍ່ແມ່ນເງິນໝົດ");
  });
});

describe("errorText for a local server that isn't running", () => {
  it("tells how to start LM Studio's server, not just the app", () => {
    const t = errorText({ kind: "local_server_down", detail: "LM Studio" });
    expect(t).toContain("Developer");
    expect(t).toContain("lms server start");
  });

  it("keeps the Ollama and generic wording", () => {
    expect(errorText({ kind: "local_server_down", detail: "Ollama" })).toContain("ollama serve");
    expect(errorText({ kind: "local_server_down", detail: "local server" })).toContain("local server ບໍ່ໄດ້ເປີດຢູ່");
  });
});

describe("mode spend display", () => {
  it("formats cost, tiny cost and unknown prices", async () => {
    const { formatCost } = await import("./brain");
    expect(formatCost({ cost: 0, tokens: 0, unpriced: false })).toBe("$0");
    expect(formatCost({ cost: 0.004, tokens: 9000, unpriced: false })).toBe("<$0.01");
    expect(formatCost({ cost: 1.234, tokens: 1, unpriced: true })).toBe("$1.23+");
    expect(formatCost({ cost: 0, tokens: 45_300, unpriced: true })).toBe("45k token");
  });

  it("periods start at local midnight and on the 1st", async () => {
    const { periodStarts } = await import("./brain");
    const now = new Date(2026, 10, 18, 15, 30);
    const { dayStart, monthStart } = periodStarts(now);
    expect(new Date(dayStart * 1000).getHours()).toBe(0);
    expect(new Date(dayStart * 1000).getDate()).toBe(18);
    expect(new Date(monthStart * 1000).getDate()).toBe(1);
    expect(monthStart).toBeLessThan(dayStart);
  });
});
