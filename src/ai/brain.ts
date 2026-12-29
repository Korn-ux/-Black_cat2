import { invoke } from "@tauri-apps/api/core";
import type { AttachInfo } from "../chat/attach";
import type { BackendVideoFrames } from "../chat/video";

/** Mirrors brain::Settings in Rust. The API key is never part of it. */
export interface Settings {
  provider: string;
  base_url: string;
  model: string;
  share_apps: boolean;
}

export interface Preset {
  id: string;
  label: string;
  baseUrl: string;
  needsKey: boolean;
  defaultModel?: string;
  /** Fallback model choices shown before/when live model listing isn't available. */
  fallbackModels?: string[];
  modelHint: string;
  /** Group in the provider list. Default "api". */
  group?: "subscription" | "api" | "local";
}

/** Monthly plans used through the agent CLI the user is logged in to. */
export const SUBSCRIPTION_PRESETS: Preset[] = [
  {
    id: "antigravity",
    label: "Google Antigravity (CLI)",
    baseUrl: "local://antigravity",
    needsKey: false,
    defaultModel: "gemini-helium-high",
    fallbackModels: [
      "default",
      "gemini-helium-high",
      "gemini-helium-xhigh",
      "gemini-helium-medium",
      "gemini-helium-low",
      "gemini-4-hydrogen-high",
      "gemini-4-hydrogen-xhigh",
      "gemini-4-hydrogen-medium",
      "gemini-4-hydrogen-low",
    ],
    modelHint: "gemini-helium-high, gemini-helium-medium, gemini-4-hydrogen-high",
    group: "subscription",
  },
  {
    id: "gemini-cli",
    label: "Google Gemini (CLI)",
    baseUrl: "local://gemini-cli",
    needsKey: false,
    defaultModel: "auto",
    fallbackModels: ["auto", "gemini-2.5-pro", "gemini-3.5-flash", "gemini-3.1-flash-lite"],
    modelHint: "auto, gemini-2.5-pro, gemini-3.5-flash, gemini-3.1-flash-lite",
    group: "subscription",
  },
  {
    id: "claude-cli",
    label: "Claude (Claude Code CLI)",
    baseUrl: "local://claude-cli",
    needsKey: false,
    defaultModel: "default",
    modelHint: "default, opus, sonnet, haiku",
    group: "subscription",
  },
  {
    id: "codex-cli",
    label: "ChatGPT (Codex CLI)",
    baseUrl: "local://codex-cli",
    needsKey: false,
    defaultModel: "default",
    modelHint: "default ຫຼື ຊື່ model ເຊັ່ນ gpt-6-luna",
    group: "subscription",
  },
];

/** Mirrors brain::accounts::AccountStatus. */
export interface AccountStatus {
  installed: boolean;
  logged_in: boolean;
  method: "plan" | "api" | "other" | "none";
  email: string | null;
  plan: string | null;
}

/** One account known to Black Cat across any monthly-plan CLI. */
export interface CliAccount {
  email: string;
  active: boolean;
  saved: boolean;
  plan?: string | null;
}

/** One Google account known to Black Cat (saved for 1-click switch or discovered in ~/.gemini). */
export interface GoogleAccount {
  email: string;
  active: boolean;
  saved: boolean;
}

/** Sign-in of a monthly-plan CLI (each CLI signs in through the browser itself). */
export const planAccount = {
  status: (provider: string) => invoke<AccountStatus>("plan_account", { provider }),
  login: (provider: string) => invoke<AccountStatus>("plan_login", { provider }),
  cancel: () => invoke<void>("plan_login_cancel"),
  submitCode: (code: string) => invoke<void>("plan_login_code", { code }),
  logout: (provider: string) => invoke<AccountStatus>("plan_logout", { provider }),
  listGoogle: () => invoke<GoogleAccount[]>("google_accounts"),
  switchGoogle: (email: string) => invoke<AccountStatus>("google_account_switch", { email }),
  addGoogle: () => invoke<AccountStatus>("google_account_add"),
  removeGoogle: (email: string) => invoke<AccountStatus>("google_account_remove", { email }),
  listAccounts: (provider: string) => invoke<CliAccount[]>("cli_accounts", { provider }),
  switchAccount: (provider: string, email: string) => invoke<AccountStatus>("cli_account_switch", { provider, email }),
  removeAccount: (provider: string, email: string) => invoke<AccountStatus>("cli_account_remove", { provider, email }),
};

/** One line about who is signed in. */
export function accountText(a: AccountStatus, name: string): string {
  if (!a.installed) return `ຍັງບໍ່ໄດ້ຕິດຕັ້ງ ${name}`;
  if (!a.logged_in) return "ຍັງບໍ່ໄດ້ login";
  const who = [a.email, a.plan].filter(Boolean).join(" · ");
  if (a.method === "api") return `⚠ ໃຊ້ API key (ເສຍເງິນຕາມການໃຊ້), ບໍ່ແມ່ນແພັກເກັດ${who ? `: ${who}` : ""}`;
  if (a.method === "plan") return `✓ Login ແລ້ວ${who ? `: ${who}` : name.includes("Codex") ? " ດ້ວຍບັນຊີ ChatGPT" : ""}`;
  return `✓ Login ແລ້ວ${who ? `: ${who}` : ""}`;
}

export function isSubscription(provider: string): boolean {
  return SUBSCRIPTION_PRESETS.some((p) => p.id === provider);
}

/** How to set each CLI up, shown under the provider list. */
export const SUBSCRIPTION_SETUP: Record<string, string> = {
  "antigravity": "ຕິດຕັ້ງ Antigravity CLI (agy) ແລ້ວພິມ agy ໃນ terminal ເພື່ອ login ດ້ວຍບັນຊີ Google ເທື່ອດຽວ.",
  "gemini-cli": "ຕິດຕັ້ງ Gemini CLI (npm i -g @google/gemini-cli) ແລ້ວພິມ gemini ໃນ terminal ເພື່ອ login ດ້ວຍບັນຊີ Google ເທື່ອດຽວ.",
  "claude-cli": "ຕິດຕັ້ງ Claude Code ແລ້ວພິມ claude ໃນ terminal ເພື່ອ login ດ້ວຍບັນຊີ Claude ເທື່ອດຽວ.",
  "codex-cli": "ພິມ codex login ໃນ terminal ເພື່ອ login ດ້ວຍບັນຊີ ChatGPT ເທື່ອດຽວ.",
};

export const PRESETS: Preset[] = [
  {
    id: "anthropic",
    label: "Anthropic (Claude)",
    baseUrl: "https://api.anthropic.com/v1",
    needsKey: true,
    defaultModel: "claude-opus-5-5",
    fallbackModels: ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-4-5"],
    modelHint: "claude-opus-5-5",
  },
  {
    id: "openai",
    label: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    needsKey: true,
    defaultModel: "gpt-4o",
    fallbackModels: ["gpt-4o", "gpt-4o-mini", "o3-mini"],
    modelHint: "ກົດ ↻ ເພື່ອເລືອກ model",
  },
  {
    id: "ollama",
    label: "Ollama (ໃນເຄື່ອງ)",
    baseUrl: "http://localhost:11434/v1",
    needsKey: false,
    modelHint: "ຊື່ model ທີ່ pull ໄວ້ແລ້ວ",
    group: "local",
  },
  {
    id: "lmstudio",
    label: "LM Studio (ໃນເຄື່ອງ)",
    baseUrl: "http://localhost:1234/v1",
    needsKey: false,
    modelHint: "model ທີ່ໂຫຼດໄວ້ໃນ LM Studio",
    group: "local",
  },
  {
    id: "gemini",
    label: "Google Gemini (AI Studio)",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    needsKey: true,
    defaultModel: "gemini-2.5-flash",
    fallbackModels: ["gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.0-flash"],
    modelHint: "ແນະນຳ: gemini-2.5-flash ຫຼື gemini-2.5-pro",
  },
  {
    id: "nous",
    label: "Nous Portal (Hermes)",
    baseUrl: "https://inference-api.nousresearch.com/v1",
    needsKey: true,
    modelHint: "ເອົາ key ຈາກ portal.nousresearch.com, ແລ້ວກົດ ↻",
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    needsKey: true,
    fallbackModels: ["google/gemini-2.5-flash", "anthropic/claude-sonnet-4", "openai/gpt-4o"],
    modelHint: "ກົດ ↻ ເພື່ອເລືອກ model",
  },
  {
    id: "nvidia",
    label: "NVIDIA",
    baseUrl: "https://integrate.api.nvidia.com/v1",
    needsKey: true,
    fallbackModels: ["meta/llama-3.3-70b-instruct", "deepseek-ai/deepseek-r1"],
    modelHint: "ກົດ ↻ ເພື່ອເລືອກ model",
  },
  { id: "custom", label: "ອື່ນໆ (OpenAI-compatible)", baseUrl: "", needsKey: false, modelHint: "model id" },
];

/** Remember the last model chosen per provider so switching back restores it. */
export function rememberModel(provider: string, model: string): void {
  const m = model.trim();
  if (!provider || !m) return;
  try {
    localStorage.setItem(`blackcat.lastModel.${provider}`, m);
  } catch {
    // ignore storage errors
  }
}

export function rememberedModel(provider: string): string | null {
  try {
    return localStorage.getItem(`blackcat.lastModel.${provider}`) || null;
  } catch {
    return null;
  }
}

export function presetOf(id: string): Preset {
  return PRESETS.find((p) => p.id === id) ?? SUBSCRIPTION_PRESETS.find((p) => p.id === id) ?? PRESETS[PRESETS.length - 1];
}

export interface Caps {
  vision: boolean | null;
  tools: boolean | null;
}

export function defaultSettings(id = "antigravity"): Settings {
  const p = presetOf(id);
  return { provider: p.id, base_url: p.baseUrl, model: p.defaultModel ?? "", share_apps: true };
}

/** Poses the model may ask for with a [pose:NAME] tag. */
export const POSES = ["idle", "dance", "music", "sit", "perch", "laydown", "sleep"] as const;
export type Pose = (typeof POSES)[number];
export function isPose(x: unknown): x is Pose {
  return typeof x === "string" && (POSES as readonly string[]).includes(x);
}

// ---------------------------------------------------------------- commands

export interface Reply {
  text: string;
  pose: string | null;
  /** Being read aloud; keep talking until voice-speaking turns false. */
  spoken: boolean;
  /** Extra note for the user (stopped, tools unavailable, step limit). */
  notice: string | null;
  /** Failed after something was already said or done; show with errorText. */
  error: unknown | null;
  /** In Normal mode she asked to switch to High mode (her reason). */
  suggest_high: string | null;
  /** The chat this turn was saved in. */
  chat: number;
  /** The saved id of the message sent (to delete it later). */
  message: number;
  /** Steps she took and files she made (saved with the reply). */
  extra: TurnExtra;
}

/** One tool step of a turn, as saved with her reply. */
export interface SavedStep {
  summary: string;
  status: "asking" | "running" | "done" | "denied" | "error";
  /** Why it failed (failed steps only). */
  detail?: string;
}

/** A file she wrote during a turn. */
export interface SavedWork {
  path: string;
  name: string;
}

export interface TurnExtra {
  steps: SavedStep[];
  works: SavedWork[];
  secs: number;
}

/** A saved conversation, for the list in the chat panel. */
export interface ChatInfo {
  id: number;
  title: string;
  /** Unix seconds of the last message. */
  updated_at: number;
  messages: number;
}

export interface ChatLine {
  /** Row id (a user message's id deletes it and her answer). */
  id: number;
  role: "user" | "assistant";
  text: string;
  /** Her replies that used tools or made files. */
  extra?: TurnExtra;
}

/** A chat and its messages. id 0 = a new chat with nothing saved yet. */
export interface OpenChat {
  id: number;
  lines: ChatLine[];
}

/** Normal = budget (cheap model, everyday tools); High = the strong model, every tool. */
export type Tier = "normal" | "high";

export interface Spend {
  /** USD for requests with a known price. */
  cost: number;
  tokens: number;
  /** Some requests' prices are unknown: cost is a floor. */
  unpriced: boolean;
}

export interface ModeView {
  mode: Tier;
  normal: Settings | null;
  high: Settings | null;
  today: Spend;
  month: Spend;
  budget: { monthly: number };
  /** Past this month's High-mode limit: switching to High needs a yes. */
  over_budget: boolean;
  /** The brain is a monthly plan: no modes, so no switch to show. */
  plan: boolean;
}

/** brain_mode_set refused: High mode past the monthly limit needs a yes. */
export function isOverBudget(err: unknown): boolean {
  return String(err).includes("over_budget");
}

/** Unix seconds of local midnight today and of the 1st of this month. */
export function periodStarts(now = new Date()): { dayStart: number; monthStart: number } {
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const month = new Date(now.getFullYear(), now.getMonth(), 1);
  return { dayStart: Math.floor(day.getTime() / 1000), monthStart: Math.floor(month.getTime() / 1000) };
}

/** "$0.04", "<$0.01", "$0" — with "+" when some prices are unknown. */
export function formatCost(s: Spend): string {
  const plus = s.unpriced ? "+" : "";
  if (s.cost === 0) return s.unpriced ? `${formatTokens(s.tokens)} token` : "$0";
  if (s.cost < 0.01) return `<$0.01${plus}`;
  return `$${s.cost.toFixed(2)}${plus}`;
}

export function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(n);
}

export interface CheckpointSummary {
  id: string;
  kind: "chat" | "job";
  title: string;
  chat_id: number;
  error: string;
  updated_at: number;
}

export interface SkillSuggestion {
  signature: string;
  sample_prompt: string;
  steps_summary: string;
  count: number;
}

export const brain = {
  send: (
    text: string,
    localTime: string,
    images: { media_type: string; base64: string }[] = [],
    files: string[] = [],
    /** An earlier message (and her answer) this one replies to. */
    replyTo: { user: string; reply: string } | null = null,
    /** Attach a live screenshot of the primary monitor with this message. */
    watchScreen = false,
    /** Context note describing keyframes extracted from attached videos. */
    videoNote = "",
  ) =>
    invoke<Reply>("chat_send", {
      text,
      localTime,
      images: images.length ? images : null,
      files: files.length ? files : null,
      replyTo,
      monthStart: periodStarts().monthStart,
      watchScreen: watchScreen || null,
      videoNote: videoNote || null,
    }),
  /** Pick pictures, videos and documents to attach (paths; empty if cancelled). */
  attachPick: () => invoke<string[]>("attach_pick"),
  /** Pick one or more folders to attach as project/directory context. */
  attachPickFolder: () => invoke<string[]>("attach_pick_folder"),
  /** Check files before they are shown attached. */
  attachInfo: (paths: string[]) => invoke<AttachInfo[]>("attach_info", { paths }),
  /** A picture file's bytes. */
  attachImage: (path: string) => invoke<{ media_type: string; base64: string }>("attach_image", { path }),
  /** Raw video bytes (ArrayBuffer) for keyframe extraction in the WebView. */
  attachVideo: (path: string) => invoke<ArrayBuffer>("attach_video", { path }),
  /** Fallback keyframe extraction via ffmpeg when WebView2 cannot decode a video. */
  attachVideoFrames: (path: string, maxFrames?: number) =>
    invoke<BackendVideoFrames>("attach_video_frames", { path, maxFrames: maxFrames ?? null }),
  /** true / false, or null when the model doesn't say. */
  canSee: () => invoke<boolean | null>("model_can_see").catch(() => null),
  /** What the saved model can do; null = unknown. */
  caps: () => invoke<Caps>("model_caps").catch((): Caps => ({ vision: null, tools: null })),
  getSettings: (tier: Tier = "high") => invoke<{ settings: Settings | null; has_key: boolean }>("get_settings", { tier }),
  hasKey: (provider: string) => invoke<boolean>("has_key", { provider }),
  saveSettings: (settings: Settings, apiKey?: string, tier: Tier = "high") =>
    invoke<void>("save_settings", { settings, apiKey: apiKey || null, tier }),
  mode: () => {
    const { dayStart, monthStart } = periodStarts();
    return invoke<ModeView>("brain_mode_get", { dayStart, monthStart });
  },
  /** Rejects with "over_budget" (see isOverBudget) unless `pastBudget`. */
  setMode: (mode: Tier, pastBudget = false) =>
    invoke<void>("brain_mode_set", { mode, monthStart: periodStarts().monthStart, pastBudget }),
  /** Monthly High-mode limit in USD; 0 = none. */
  setBudget: (monthly: number) => invoke<void>("brain_budget_set", { monthly }),
  /** One tiny request with these settings; resolves to her greeting. */
  test: (settings: Settings, apiKey?: string) => invoke<string>("brain_test", { settings, apiKey: apiKey || null }),
  forgetKey: (provider: string) => invoke<void>("forget_key", { provider }),
  listModels: (settings: Settings, apiKey?: string) =>
    invoke<string[]>("list_models", { settings, apiKey: apiKey || null }),
  lastReply: () => invoke<string | null>("last_reply"),
  chatCurrent: () => invoke<OpenChat>("chat_current"),
  chatList: () => invoke<ChatInfo[]>("chat_list"),
  /** Open a saved chat (0 = start a new one). */
  chatOpen: (id: number) => invoke<OpenChat>("chat_open", { id }),
  /** Delete a chat; returns the chat that is current afterwards. */
  chatDelete: (id: number) => invoke<OpenChat>("chat_delete", { id }),
  /** Name a chat; returns the name as saved. */
  chatRename: (id: number, title: string) => invoke<string>("chat_rename", { id, title }),
  /** Delete one message of a chat and her answer to it; returns the chat as it is now. */
  chatDeleteTurn: (chat: number, id: number) => invoke<OpenChat>("chat_delete_turn", { chat, id }),
  resetMemory: () => invoke<void>("reset_memory"),
  openMemories: () => invoke<void>("open_memories"),
  openPersonality: () => invoke<void>("open_personality"),
  checkpointList: () => invoke<CheckpointSummary[]>("checkpoint_list"),
  checkpointDismiss: (id: string) => invoke<CheckpointSummary[]>("checkpoint_dismiss", { id }),
  skillSuggestionsList: () => invoke<SkillSuggestion[]>("skill_suggestions_list"),
  skillSuggestionDismiss: (signature: string) => invoke<SkillSuggestion[]>("skill_suggestion_dismiss", { signature }),
  chatResume: (id: string, localTime: string) =>
    invoke<Reply>("chat_resume", { id, localTime, monthStart: periodStarts().monthStart }),
  jobResume: (id: string) => invoke<number>("agent_job_resume", { id }),
};

/** e.g. "Sunday 16 November, 22:10" in the user's own time zone. */
export function localTimeString(): string {
  return new Date().toLocaleString("en-GB", {
    weekday: "long",
    day: "numeric",
    month: "long",
    hour: "2-digit",
    minute: "2-digit",
  });
}

// ---------------------------------------------------------------- errors

interface BrainError {
  kind: string;
  detail?: string | number;
}

function isBrainError(e: unknown): e is BrainError {
  return typeof e === "object" && e !== null && typeof (e as BrainError).kind === "string";
}

export function errorKind(e: unknown): string | null {
  return isBrainError(e) ? e.kind : null;
}

/** Plain-language (Lao) explanation of a failed request. */
export function errorText(e: unknown): string {
  if (!isBrainError(e)) return `ມີບັນຫາ: ${String(e)}`;
  const d = String(e.detail ?? "");
  switch (e.kind) {
    case "not_configured":
      return "ຍັງບໍ່ໄດ້ເລືອກ AI ເທື່ອ ⚙️ ຕັ້ງຄ່າກ່ອນເດີ້";
    case "missing_key":
      return "ຍັງບໍ່ມີ API key 🔑 ໃສ່ໃນໜ້າຕັ້ງຄ່າກ່ອນເດີ້";
    case "bad_key":
      return "API key ບໍ່ຖືກຕ້ອງ ຫຼື ໝົດອາຍຸແລ້ວ 😣 ກວດເບິ່ງໃນໜ້າຕັ້ງຄ່າ";
    case "quota":
      return quotaText(String(d));
    case "rate_limited": {
      const s = Number(d) || 0;
      const wait = s > 0 ? `ລໍ ${waitText(s)} ` : "ລໍຈັກໜ່ອຍ ";
      return `ຖາມໄວເກີນທີ່ບັນຊີນີ້ອະນຸຍາດ (ຈຳກັດຕໍ່ນາທີ, ບໍ່ແມ່ນເງິນໝົດ) 😮‍💨 ${wait}ແລ້ວຖາມໃໝ່ເດີ້`;
    }
    case "region_blocked":
      return "ຜູ້ໃຫ້ບໍລິການ AI ນີ້ບໍ່ເປີດໃຫ້ໃຊ້ໃນປະເທດຂອງເຈົ້າ 🌏 ລອງ Gemini, Claude ຫຼື OpenRouter";
    case "offline":
      return "ເຊື່ອມອິນເຕີເນັດບໍ່ໄດ້ 📡 ກວດເບິ່ງເນັດກ່ອນເດີ້";
    case "local_server_down":
      if (d === "Ollama") return "Ollama ບໍ່ໄດ້ເປີດຢູ່ 💤 ເປີດແອັບ Ollama (ຫຼື ພິມ ollama serve) ແລ້ວລອງໃໝ່";
      // The LM Studio app can be open with a model loaded while its server is off.
      if (d === "LM Studio")
        return "LM Studio ຍັງບໍ່ໄດ້ເປີດ Local Server 💤 ໃນ LM Studio ໄປແທັບ Developer ແລ້ວປ່ຽນ Status ເປັນ Running (ຫຼື ພິມ lms server start), ແລ້ວກົດ ↻ ໂຫຼດ model ອີກເທື່ອ";
      return `${d} ບໍ່ໄດ້ເປີດຢູ່ 💤 ເປີດ server ກ່ອນ ແລ້ວລອງໃໝ່`;
    case "model_not_found":
      return `ບໍ່ພົບ model "${d}" 🤔 ກວດຊື່ໃນໜ້າຕັ້ງຄ່າ (Ollama: ollama pull ${d || "<model>"})`;
    case "model_retired": {
      const [old, next] = (d ?? "").split("|");
      return next
        ? `Google ປິດ model "${old}" ໃຫ້ຜູ້ໃຊ້ໃໝ່ແລ້ວ 🪦 ປ່ຽນເປັນ ${next} ໃນໜ້າຕັ້ງຄ່າ`
        : `model "${old}" ຖືກປິດແລ້ວ 🪦 ເລືອກ model ອື່ນໃນໜ້າຕັ້ງຄ່າ`;
    }
    case "model_cant_chat":
      return `model "${d}" ໃຊ້ລົມບໍ່ໄດ້ 🙅 (ເປັນ model ແບບ Live, embedding ຫຼື ສ້າງຮູບ). ເລືອກ model ອື່ນໃນໜ້າຕັ້ງຄ່າ`;
    case "timeout":
      return `AI ບໍ່ຕອບພາຍໃນ ${d} ວິນາທີ ⏳ ເຊີບເວີອາດຫຍຸ້ງ: ລອງໃໝ່ ຫຼື ປ່ຽນ model ໃນໜ້າຕັ້ງຄ່າ`;
    case "server_busy":
      return `ເຊີບເວີ AI ຫຍຸ້ງຢູ່${d ? ` (${d})` : ""} ⏳ ລໍຈັກໜ່ອຍແລ້ວຖາມໃໝ່ ຫຼື ປ່ຽນ model ໃນໜ້າຕັ້ງຄ່າ`;
    case "images_unsupported":
      return "model ນີ້ເບິ່ງຮູບບໍ່ໄດ້ 🖼️ ລອງ model ທີ່ເຫັນຮູບ (ເຊັ່ນ gemma3, Claude)";
    case "tools_unsupported":
      return "model ນີ້ໃຊ້ tool ບໍ່ໄດ້ 🛠️";
    case "refused":
      return "ອັນນີ້ຂໍບໍ່ຕອບເດີ້ 🙏";
    case "agent_cli":
      return agentCliText(d);
    default:
      return `ມີບັນຫາ: ${d || e.kind}`;
  }
}

/** 37 → "37 ວິນາທີ", 432 → "8 ນາທີ", 7200 → "2 ຊົ່ວໂມງ". */
function waitText(s: number): string {
  if (s < 60) return `${s} ວິນາທີ`;
  if (s < 3600) return `${Math.ceil(s / 60)} ນາທີ`;
  return `${Math.ceil(s / 3600)} ຊົ່ວໂມງ`;
}

/** Detail "kind|model|provider message" (see quota.rs). */
function quotaText(d: string): string {
  const [kind = "", model = ""] = d.split("|", 2);
  const said = d.split("|").slice(2).join("|").trim();
  const quote = said ? `\nຂໍ້ຄວາມຈາກຜູ້ໃຫ້ບໍລິການ: "${said}"` : "";
  switch (kind) {
    case "credit":
      return (
        "ບັນຊີ API ນີ້ບໍ່ມີເງິນ (credit) ເຫຼືອ 💸 ປ່ຽນ model ບໍ່ຊ່ວຍ: ຕ້ອງເຕີມເງິນໃນໜ້າ Billing ຂອງເວັບຜູ້ໃຫ້ບໍລິການ. " +
        "ໝາຍເຫດ: ChatGPT Plus ຫຼື Claude Pro ໃຊ້ກັບ API ບໍ່ໄດ້, ຕ້ອງເຕີມແຍກ. ຫຼື ໃຊ້ Gemini (ມີຟຣີ) ແທນ" +
        quote
      );
    case "daily":
      return `ໂຄຕ້າມື້ນີ້ຂອງ ${model || "model ນີ້"} ໝົດແລ້ວ 📅 ລໍມື້ໃໝ່ ຫຼື ປ່ຽນ model ອື່ນໃນໜ້າຕັ້ງຄ່າ (ໂຄຕ້າແຍກຕາມ model)` + quote;
    default:
      return "ບັນຊີ AI ປະຕິເສດເພາະເກີນໂຄຕ້າ 💸 ລໍຈັກໜ່ອຍແລ້ວລອງໃໝ່, ຖ້າຍັງບໍ່ໄດ້ ກວດເງິນ/ໂຄຕ້າໃນເວັບຜູ້ໃຫ້ບໍລິການ" + quote;
  }
}

/** Detail "kind|cli name|its words" (see agent_cli.rs). */
function agentCliText(d: string): string {
  const [kind = "", cli = "CLI"] = d.split("|", 2);
  const said = d.split("|").slice(2).join("|").trim();
  const quote = said ? `\nຂໍ້ຄວາມຈາກ ${cli}: "${said}"` : "";
  switch (kind) {
    case "missing":
      return `ບໍ່ພົບ ${cli} ໃນເຄື່ອງ 🔍 ຕິດຕັ້ງ ແລະ login ກ່ອນ (ວິທີຢູ່ໃນ ຕັ້ງຄ່າ → ສະໝອງ)`;
    case "login":
      return `${cli} ຍັງບໍ່ໄດ້ login ຫຼື login ໝົດອາຍຸ 🔑 ເປີດ terminal ແລ້ວ login ໃໝ່ (ວິທີຢູ່ໃນ ຕັ້ງຄ່າ → ສະໝອງ)` + quote;
    case "limit":
      return `ແພັກເກັດຂອງ ${cli} ໃຊ້ຮອດຂີດຈຳກັດແລ້ວ 📅 ລໍໃຫ້ຂີດຈຳກັດຣີເຊັດ ຫຼື ປ່ຽນໄປໃຊ້ສະໝອງອື່ນ` + quote;
    case "tool":
      return `${cli} ພະຍາຍາມໃຊ້ເຄື່ອງມືຂອງມັນເອງ ເລີຍຢຸດມັນໄວ້ 🛑 (ທຸກ tool ຕ້ອງຜ່ານການອະນຸຍາດຂອງ Black Cat). ຖາມໃໝ່ອີກເທື່ອ`;
    case "timeout":
      return `${cli} ຕອບຊ້າເກີນໄປ (timeout) ⏳ ລອງສົ່ງໃໝ່ ຫຼື ກົດສືບຕໍ່` + quote;
    case "offline":
      return `ການເຊື່ອມຕໍ່ກັບ ${cli} ຫຼຸດກາງຄັນ 📡 ກວດອິນເຕີເນັດແລ້ວລອງໃໝ່` + quote;
    case "busy":
      return `ເຊີເວີ ${cli} ກຳລັງແໜ້ນຊົ່ວຄາວ ⏳ ລໍແປັບໜຶ່ງແລ້ວລອງໃໝ່` + quote;
    default:
      return `${cli} ຕອບບໍ່ໄດ້ 😣 ລອງໃໝ່ ຫຼື ກົດ Test ໃນໜ້າຕັ້ງຄ່າ` + quote;
  }
}

/** Errors that the settings panel can fix. */
export function needsSettings(e: unknown): boolean {
  const k = errorKind(e);
  return k === "not_configured" || k === "missing_key" || k === "bad_key" || k === "model_not_found" || k === "model_cant_chat" || k === "model_retired";
}
