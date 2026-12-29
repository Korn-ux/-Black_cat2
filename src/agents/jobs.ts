import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { errorText } from "../ai/brain";

export type Stage =
  | { kind: "queued" }
  | { kind: "working"; round: number }
  | { kind: "reviewing"; round: number }
  | { kind: "saving" }
  | { kind: "done"; path: string; problems: number }
  | { kind: "not_saved" }
  | { kind: "failed"; error: unknown | null; why: string }
  | { kind: "cancelled" };

/** One of the team's background jobs (brain/agents/mod.rs JobView). */
export interface Job {
  id: number;
  agent: "dev" | "design" | "creative" | "research" | "test";
  agent_id?: string;
  /** "ທີມສ້າງສັນ", … */
  label: string;
  title: string;
  section: string;
  provider?: string;
  model?: string;
  workflow_id?: string | null;
  step_info?: string | null;
  stage: Stage;
  /** Unix seconds. */
  started: number;
}

export const jobs = {
  list: () => invoke<Job[]>("agent_jobs_list"),
  cancel: (id: number) => invoke<void>("agent_job_cancel", { id }),
};

export function finished(s: Stage): boolean {
  return s.kind === "done" || s.kind === "not_saved" || s.kind === "failed" || s.kind === "cancelled";
}

/** Where a job is, in a few Lao words. */
export function stageText(s: Stage): string {
  switch (s.kind) {
    case "queued":
      return "ລໍຄິວ";
    case "working":
      return s.round === 0 ? "ກຳລັງເຮັດ" : `ກຳລັງແກ້ຕາມຜູ້ກວດ (ຮອບ ${s.round})`;
    case "reviewing":
      return "agent-devil ກຳລັງກວດ";
    case "saving":
      return "ລໍເຈົ້າອະນຸຍາດບັນທຶກ";
    case "done":
      return s.problems ? `ແລ້ວ · ມີຂໍ້ສັງເກດ ${s.problems} ຂໍ້ທ້າຍໄຟລ໌` : "ແລ້ວ · ບັນທຶກແລ້ວ";
    case "not_saved":
      return "ແລ້ວ · ບໍ່ໄດ້ບັນທຶກ";
    case "failed":
      return s.error ? errorText(s.error) : `ບໍ່ສຳເລັດ: ${s.why}`;
    case "cancelled":
      return "ຍົກເລີກແລ້ວ";
  }
}

/** Jobs to show: every open one, and finished ones not dismissed yet. */
export function visibleJobs(all: Job[], dismissed: Set<number>): Job[] {
  return all.filter((j) => !finished(j.stage) || !dismissed.has(j.id));
}

/** This session's jobs, live. */
export function useJobs(): Job[] {
  const [list, setList] = useState<Job[]>([]);
  useEffect(() => {
    jobs.list().then(setList).catch(() => {});
    const off = listen<Job[]>("agent-jobs", (e) => setList(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);
  return list;
}
