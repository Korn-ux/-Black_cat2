import { describe, expect, it } from "vitest";
import { SUBSCRIPTION_PRESETS, SUBSCRIPTION_SETUP, accountText, defaultSettings, errorText, isSubscription, presetOf } from "./brain";

describe("monthly-plan brains", () => {
  it("match the Rust ids and need no key or URL", () => {
    expect(SUBSCRIPTION_PRESETS.map((p) => p.id)).toEqual(["antigravity", "gemini-cli", "claude-cli", "codex-cli"]);
    for (const p of SUBSCRIPTION_PRESETS) {
      expect(p.needsKey).toBe(false);
      expect(p.group).toBe("subscription");
      expect(SUBSCRIPTION_SETUP[p.id]).toBeTruthy();
      // Non-empty so the save check and the model auto-load still work.
      expect(defaultSettings(p.id)).toMatchObject({ provider: p.id, base_url: `local://${p.id}` });
    }
    expect(presetOf("codex-cli").label).toContain("Codex");
    expect(isSubscription("antigravity")).toBe(true);
    expect(isSubscription("gemini-cli")).toBe(true);
    expect(isSubscription("claude-cli")).toBe(true);
    expect(isSubscription("anthropic")).toBe(false);
    expect(isSubscription("gemini")).toBe(false);
  });

  it("explain each failure in Lao", () => {
    expect(errorText({ kind: "agent_cli", detail: "missing|Claude Code|" })).toContain("ບໍ່ພົບ Claude Code");
    const login = errorText({ kind: "agent_cli", detail: "login|Codex|API key not valid" });
    expect(login).toContain("login");
    expect(login).toContain('"API key not valid"');
    expect(errorText({ kind: "agent_cli", detail: "limit|Codex|usage limit" })).toContain("ຂີດຈຳກັດ");
    expect(errorText({ kind: "agent_cli", detail: "tool|Codex|command_execution" })).toContain("ຢຸດມັນໄວ້");
    expect(errorText({ kind: "agent_cli", detail: "failed|Codex|" })).toContain("Codex ຕອບບໍ່ໄດ້");
  });
});

describe("plan account line", () => {
  const base = { installed: true, logged_in: true, method: "plan" as const, email: null, plan: null };
  it("says who is signed in, or what is missing", () => {
    expect(accountText({ ...base, installed: false, logged_in: false }, "Claude")).toBe("ຍັງບໍ່ໄດ້ຕິດຕັ້ງ Claude");
    expect(accountText({ ...base, logged_in: false, method: "none" }, "Claude")).toBe("ຍັງບໍ່ໄດ້ login");
    expect(accountText({ ...base, email: "a@b.c", plan: "max" }, "Claude")).toBe("✓ Login ແລ້ວ: a@b.c · max");
    expect(accountText(base, "ChatGPT (Codex CLI)")).toBe("✓ Login ແລ້ວ ດ້ວຍບັນຊີ ChatGPT");
    expect(accountText({ ...base, method: "api" }, "Codex")).toContain("ບໍ່ແມ່ນແພັກເກັດ");
  });
});
