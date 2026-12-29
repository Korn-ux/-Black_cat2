import { invoke } from "@tauri-apps/api/core";

/** Mirrors settings::CharacterSettings. */
export interface CharacterSettings {
  scale: number;
  speed: number;
  no_perch: string[];
  sunglasses: boolean;
}

export interface Appearance {
  character: CharacterSettings;
  quiet: boolean;
  show_player: boolean;
}

export interface GeneralSettings {
  quiet: boolean;
  onboarded: boolean;
  show_player: boolean;
}

export type ToolsMode = "research" | "balanced";

export interface BrainOverride {
  provider: string;
  base_url: string;
  model: string;
}

export interface TeamAgentConfig {
  brain: BrainOverride | null;
  tools_mode: ToolsMode;
}

export interface TeamConfig {
  builtins: Record<string, TeamAgentConfig>;
  devil: BrainOverride | null;
}

export interface ProviderStatus {
  provider: string;
  label: string;
  base_url: string;
  default_model: string;
  kind: "subscription" | "api" | "local";
  ready: boolean;
}

export interface CustomAgent {
  id: string;
  label: string;
  role: string;
  craft: string;
  default_section: "cars" | "creative" | "notes" | "documents";
  brain?: BrainOverride | null;
  tools_mode?: ToolsMode;
  quality_gates?: string[];
  anti_patterns?: string[];
}

export interface Playbook {
  id: number;
  agent_id: string;
  kind: "do" | "dont";
  rule: string;
  source_title: string;
  hits: number;
  enabled: boolean;
  updated_at: number;
}

export interface RoleStat {
  agent_id: string;
  total_runs: number;
  passed_runs: number;
  success_rate: number;
  avg_fixes: number;
  last_run_ts: number;
  needs_attention: boolean;
}

export interface EvalRun {
  id: number;
  ts: number;
  agent_id: string;
  title: string;
  passed: boolean;
  fixes: number;
  problems_found: string[];
  problems_left: string[];
}

export interface Episode {
  id: number;
  ts: number;
  agent_id: string;
  title: string;
  outcome: string;
  lessons: string;
}

export interface AuditView {
  stats: RoleStat[];
  playbooks: Playbook[];
  recent_evals: EvalRun[];
  episodes: Episode[];
}

export type Section =
  | "onboarding"
  | "brain"
  | "voice"
  | "character"
  | "memory"
  | "tools"
  | "team"
  | "audit"
  | "skills"
  | "news"
  | "usage"
  | "general";

export const appSettings = {
  appearance: () => invoke<Appearance>("appearance_get"),
  saveCharacter: (settings: CharacterSettings) => invoke<void>("character_save", { settings }),
  general: () => invoke<GeneralSettings>("general_get"),
  setQuiet: (quiet: boolean) => invoke<void>("set_quiet", { quiet }),
  setShowPlayer: (show: boolean) => invoke<void>("set_show_player", { show }),
  finishOnboarding: () => invoke<void>("finish_onboarding"),
  autostart: () => invoke<boolean>("autostart_get"),
  setAutostart: (enabled: boolean) => invoke<void>("autostart_set", { enabled }),
  open: (section?: Section) => invoke<void>("open_settings", { section: section ?? null }),
  openApps: () => invoke<string[]>("open_apps"),
  customAgentsList: () => invoke<CustomAgent[]>("custom_agents_list"),
  customAgentSave: (agent: CustomAgent) => invoke<CustomAgent[]>("custom_agent_save", { agent }),
  customAgentDelete: (id: string) => invoke<CustomAgent[]>("custom_agent_delete", { id }),
  teamConfigGet: () => invoke<TeamConfig>("team_config_get"),
  teamConfigSave: (config: TeamConfig) => invoke<TeamConfig>("team_config_save", { config }),
  teamProvidersStatus: () => invoke<ProviderStatus[]>("team_providers_status"),
  evolutionAudit: () => invoke<AuditView>("evolution_audit"),
  evolutionPlaybookAdd: (agentId: string, kind: "do" | "dont", rule: string) =>
    invoke<AuditView>("evolution_playbook_add", { agentId, kind, rule }),
  evolutionPlaybookToggle: (id: number, enabled: boolean) =>
    invoke<AuditView>("evolution_playbook_toggle", { id, enabled }),
  evolutionPlaybookDelete: (id: number) => invoke<AuditView>("evolution_playbook_delete", { id }),
};

/** Which window this page is running in. */
export const isSettingsWindow = new URLSearchParams(window.location.search).get("window") === "settings";
