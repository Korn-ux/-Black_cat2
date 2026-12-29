import { describe, expect, it } from "vitest";
import { baseUrlProblem } from "./baseUrl";

const OPENAI = "https://api.openai.com/v1";

describe("baseUrlProblem", () => {
  it("accepts the provider's own address", () => {
    expect(baseUrlProblem(OPENAI, OPENAI, "OpenAI")).toBeNull();
    expect(baseUrlProblem("https://api.openai.com/v1/", OPENAI, "OpenAI")).toBeNull();
    expect(baseUrlProblem("http://localhost:11434/v1", "http://localhost:11434/v1", "Ollama")).toBeNull();
  });

  it("offers the default when empty", () => {
    expect(baseUrlProblem("", OPENAI, "OpenAI")?.fix).toBe(OPENAI);
  });

  it("catches another provider's address", () => {
    const p = baseUrlProblem("https://generativelanguage.googleapis.com/v1beta/openai", OPENAI, "OpenAI");
    expect(p?.text).toContain("ບໍ່ແມ່ນຂອງ OpenAI");
    expect(p?.fix).toBe(OPENAI);
  });

  it("strips an endpoint pasted at the end", () => {
    expect(baseUrlProblem("https://api.openai.com/v1/chat/completions", OPENAI, "OpenAI")?.fix).toBe(OPENAI);
    expect(baseUrlProblem("https://api.anthropic.com/v1/messages", "https://api.anthropic.com/v1", "Claude")?.fix).toBe(
      "https://api.anthropic.com/v1",
    );
  });

  it("fixes a missing scheme and spaces", () => {
    expect(baseUrlProblem("api.openai.com/v1", OPENAI, "OpenAI")?.fix).toBe(OPENAI);
    expect(baseUrlProblem("https://api.openai.com/ v1", OPENAI, "OpenAI")?.fix).toBe(OPENAI);
  });

  it("only hints for custom servers", () => {
    expect(baseUrlProblem("https://my.server.com/v1", "", "ອື່ນໆ")).toBeNull();
    expect(baseUrlProblem("https://my.server.com/api", "", "ອື່ນໆ")?.fix).toBeUndefined();
  });
});
