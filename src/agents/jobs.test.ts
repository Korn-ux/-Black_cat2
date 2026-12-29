import { describe, expect, it } from "vitest";
import { finished, stageText, visibleJobs, type Job, type Stage } from "./jobs";

const job = (id: number, stage: Stage): Job => ({ id, agent: "creative", label: "ທີມສ້າງສັນ", title: `j${id}`, section: "creative", stage, started: 0 });

describe("team jobs", () => {
  it("says where a job is in Lao", () => {
    expect(stageText({ kind: "working", round: 0 })).toBe("ກຳລັງເຮັດ");
    expect(stageText({ kind: "working", round: 2 })).toContain("ຮອບ 2");
    expect(stageText({ kind: "done", path: "C:\\a.md", problems: 0 })).toBe("ແລ້ວ · ບັນທຶກແລ້ວ");
    expect(stageText({ kind: "done", path: "C:\\a.md", problems: 3 })).toContain("3 ຂໍ້");
    expect(stageText({ kind: "failed", error: null, why: "disk full" })).toContain("disk full");
    expect(stageText({ kind: "failed", error: { kind: "missing_key" }, why: "" })).not.toContain("missing_key");
  });

  it("keeps open jobs and finished ones until dismissed", () => {
    const all = [job(1, { kind: "working", round: 0 }), job(2, { kind: "cancelled" }), job(3, { kind: "not_saved" })];
    expect(visibleJobs(all, new Set([2])).map((j) => j.id)).toEqual([1, 3]);
    expect(visibleJobs(all, new Set([1, 2, 3])).map((j) => j.id)).toEqual([1]);
    expect(finished({ kind: "saving" })).toBe(false);
  });
});
