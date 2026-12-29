import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

export type Level = "safe" | "ask" | "danger";
export type Mode = "auto" | "ask" | "off";

export interface ToolView {
  name: string;
  label: string;
  level: Level;
  mode: Mode;
  choices: Mode[];
}

/** A pending Allow / Deny question. */
export interface Ask {
  id: number;
  tool: string;
  label: string;
  level: Level;
  summary: string;
  args: Record<string, unknown>;
  /** Read-only tool: may be allowed until the app closes. */
  session_ok: boolean;
  /** plan_task: the steps to approve. */
  steps: string[];
  /** Extra care needed (a Send / Pay / Delete button). */
  warning: string | null;
}

export interface Step {
  step: number;
  call_id: string;
  tool: string;
  summary: string;
  status: "asking" | "running" | "done" | "denied" | "error";
  detail: string;
}

export interface LogEntry {
  time: number;
  local_time?: string;
  tool: string;
  level?: Level;
  args?: Record<string, unknown>;
  decision: "auto" | "allowed" | "session" | "task" | "denied" | "stopped" | "disabled" | "invalid";
  ok?: boolean;
  result?: string;
  error?: string;
}

export const tools = {
  list: () => invoke<ToolView[]>("tools_get"),
  save: (modes: Record<string, Mode>) => invoke<void>("tools_save", { modes }),
  answer: (id: number, allow: boolean, session = false) => invoke<void>("tool_answer", { id, allow, session }),
  stop: () => invoke<void>("tools_stop"),
  recentLog: (limit = 30) => invoke<LogEntry[]>("tool_log_recent", { limit }),
  openLog: () => invoke<void>("open_tool_log"),
};

export const MODE_LABEL: Record<Mode, string> = {
  auto: "ເຮັດເລີຍ",
  ask: "ຖາມກ່ອນ",
  off: "ປິດ",
};

export const LEVEL_LABEL: Record<Level, string> = {
  safe: "ປອດໄພ",
  ask: "ຖາມກ່ອນ",
  danger: "ອັນຕະລາຍ",
};

/** Live tool activity: open questions, the current task's steps, screen-looking. */
export function useToolActivity() {
  const [asks, setAsks] = useState<Ask[]>([]);
  const [steps, setSteps] = useState<Step[]>([]);
  const [looking, setLooking] = useState(false);
  const [controlling, setControlling] = useState(false);

  useEffect(() => {
    const offs = [
      listen<Ask>("tool-ask", (e) => setAsks((a) => [...a, e.payload])),
      listen<number>("tool-ask-done", (e) => setAsks((a) => a.filter((x) => x.id !== e.payload))),
      listen<Step>("tool-step", (e) =>
        setSteps((list) => {
          const i = list.findIndex((s) => s.call_id === e.payload.call_id && s.step === e.payload.step);
          if (i < 0) return [...list, e.payload];
          const next = list.slice();
          next[i] = e.payload;
          return next;
        }),
      ),
      listen<boolean>("tool-looking", (e) => setLooking(e.payload)),
      listen<boolean>("tool-controlling", (e) => setControlling(e.payload)),
      listen("tool-stopped", () => {
        setAsks([]);
        setLooking(false);
        setControlling(false);
      }),
    ];
    return () => {
      offs.forEach((p) => p.then((f) => f()));
    };
  }, []);

  return { asks, steps, looking, controlling, clearSteps: () => setSteps([]) };
}
