import type { Step } from "../tools/tools";

/** What the bubble says before any reply text arrives. */
export function thinkingText(seconds: number, steps: Pick<Step, "status" | "summary">[]): string {
  const now = [...steps].reverse().find((s) => s.status === "running" || s.status === "asking");
  if (now) return now.status === "asking" ? `ລໍເຈົ້າອະນຸຍາດ: ${now.summary}` : `ກຳລັງ${now.summary}…`;
  const base = steps.length ? "ກຳລັງຄິດຂັ້ນຕໍ່ໄປ…" : "ກຳລັງຄິດ…";
  if (seconds < 2) return base;
  return seconds >= 20 ? `${base} ${seconds} ວິ (model ນີ້ຄິດດົນ)` : `${base} ${seconds} ວິ`;
}

/** One line for the finished steps: "ເຮັດໄປ 3 ຂັ້ນ" (+ how many failed). */
export function stepsSummary(steps: Pick<Step, "status">[]): string {
  const failed = steps.filter((s) => s.status === "error" || s.status === "denied").length;
  const done = `ເຮັດໄປ ${steps.length} ຂັ້ນ`;
  return failed ? `${done} · ບໍ່ສຳເລັດ ${failed}` : done;
}
