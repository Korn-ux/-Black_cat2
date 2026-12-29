//! Per-agent model configuration & balanced tool scopes for Black Cat's team.
//! Stored non-secret in `settings.json` under `"team_config"` (API keys stay in
//! Windows Credential Manager via `brain::secrets` and are never written here).

use super::custom::{self, CustomAgent};
use super::{Agent, TEAM_TOOLS};
use crate::brain::agent_cli::{self, Kind};
use crate::brain::memory::Memory;
use crate::brain::{mode, secrets, Settings};
use crate::tools::catalog::TEAM_ONLY;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::{AppHandle, Emitter};

const TEAM_CONFIG_KEY: &str = "team_config";

/// Safe balanced tools that background team agents can use when `tools_mode == Balanced`.
/// All `Ask`-level tools still pop `[ທີມ X]` Allow/Deny cards. Screen control,
/// mouse/keyboard, terminal execution, memory editing, and file deletion stay excluded.
pub const BALANCED_TOOLS: &[&str] = &["read_file", "list_folder", "write_file"];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ToolsMode {
    #[default]
    Research,
    Balanced,
}

impl ToolsMode {
    pub fn from_str_opt(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "balanced" => Self::Balanced,
            _ => Self::Research,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Research => "research",
            Self::Balanced => "balanced",
        }
    }
}

/// Optional brain override (provider + base_url + model) for one agent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BrainOverride {
    pub provider: String,
    #[serde(default)]
    pub base_url: String,
    pub model: String,
}

impl BrainOverride {
    pub fn normalized(mut self) -> Result<Self, String> {
        self.provider = self.provider.trim().to_ascii_lowercase();
        self.model = self.model.trim().to_string();
        self.base_url = self.base_url.trim().to_string();
        if self.provider.is_empty() {
            return Err("ກະລຸນາລະບຸ provider".into());
        }
        if self.base_url.is_empty() {
            self.base_url = default_base_url(&self.provider).unwrap_or_default().to_string();
        }
        if self.base_url.is_empty() {
            return Err(format!("provider '{}' ຕ້ອງລະບຸ base_url", self.provider));
        }
        if self.model.is_empty() {
            self.model = default_model_for(&self.provider).to_string();
        }
        Ok(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct TeamAgentConfig {
    pub brain: Option<BrainOverride>,
    pub tools_mode: ToolsMode,
}

/// Stored configuration for the 5 built-in roles + `agent-devil` critic.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct TeamConfig {
    pub builtins: BTreeMap<String, TeamAgentConfig>,
    pub devil: Option<BrainOverride>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ProviderStatus {
    pub provider: String,
    pub label: String,
    pub base_url: String,
    pub default_model: String,
    pub kind: &'static str,
    pub ready: bool,
}

pub fn default_base_url(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "antigravity" => "local://antigravity",
        "gemini-cli" => "local://gemini-cli",
        "claude-cli" => "local://claude-cli",
        "codex-cli" => "local://codex-cli",
        "anthropic" => "https://api.anthropic.com/v1",
        "openai" => "https://api.openai.com/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai",
        "openrouter" => "https://openrouter.ai/api/v1",
        "nvidia" => "https://integrate.api.nvidia.com/v1",
        "nous" => "https://inference-api.nousresearch.com/v1",
        "ollama" => "http://127.0.0.1:11434/v1",
        "lmstudio" => "http://127.0.0.1:1234/v1",
        _ => return None,
    })
}

pub fn default_model_for(provider: &str) -> &'static str {
    match provider {
        "antigravity" => "gemini-pro-orchestrator-neon",
        "gemini-cli" => "auto",
        "claude-cli" | "codex-cli" => "default",
        "anthropic" => "claude-opus-5-5",
        "openai" => "gpt-5.4",
        "gemini" => "gemini-3.5-flash-lite",
        "openrouter" => "openai/gpt-4o-mini",
        "ollama" => "qwen3",
        _ => "default",
    }
}

pub fn load_team_config(app: &AppHandle) -> TeamConfig {
    crate::settings::load::<TeamConfig>(app, TEAM_CONFIG_KEY).unwrap_or_default()
}

pub fn save_team_config(app: &AppHandle, mut cfg: TeamConfig) -> Result<TeamConfig, String> {
    let mut cleaned = BTreeMap::new();
    for (id, mut entry) in cfg.builtins {
        if Agent::from_id(id.trim()).is_none() {
            continue;
        }
        entry.brain = match entry.brain {
            Some(b) if !b.provider.trim().is_empty() => Some(b.normalized()?),
            _ => None,
        };
        cleaned.insert(id.trim().to_ascii_lowercase(), entry);
    }
    cfg.builtins = cleaned;
    cfg.devil = match cfg.devil {
        Some(b) if !b.provider.trim().is_empty() => Some(b.normalized()?),
        _ => None,
    };
    crate::settings::save(app, TEAM_CONFIG_KEY, &cfg)?;
    let _ = app.emit("team-config-changed", &cfg);
    Ok(cfg)
}

pub fn tools_mode_for(app: &AppHandle, agent_id: &str, custom_opt: Option<&CustomAgent>) -> ToolsMode {
    if let Some(c) = custom_opt {
        return c.tools_mode;
    }
    let cfg = load_team_config(app);
    cfg.builtins.get(agent_id).map(|c| c.tools_mode).unwrap_or_else(|| {
        if matches!(agent_id, "dev" | "test") {
            ToolsMode::Balanced
        } else {
            ToolsMode::Research
        }
    })
}

pub fn tools_for_agent(agent: Agent, mode: ToolsMode, has_project: bool) -> Vec<&'static str> {
    let mut t = TEAM_TOOLS.to_vec();
    if agent == Agent::Test || mode == ToolsMode::Balanced {
        if has_project {
            t.extend_from_slice(TEAM_ONLY);
        } else {
            t.push("probe_url");
        }
    }
    if mode == ToolsMode::Balanced {
        t.extend_from_slice(BALANCED_TOOLS);
    }
    t
}

/// Resolve the worker's `(Settings, Option<key>)` with precedence:
/// 1) per-task override, 2) agent's saved brain, 3) Black Cat's active brain.
pub fn resolve_worker_brain(
    app: &AppHandle,
    mem: &Memory,
    agent_id: &str,
    custom_opt: Option<&CustomAgent>,
    task_override: Option<BrainOverride>,
) -> Result<(Settings, Option<String>), String> {
    let base = mode::active(app, mem).1;
    let share_apps = base.as_ref().map(|s| s.share_apps).unwrap_or(true);
    let configured = if task_override.is_some() {
        task_override
    } else if let Some(c) = custom_opt.and_then(|c| c.brain.clone()) {
        Some(c)
    } else {
        load_team_config(app).builtins.get(agent_id).and_then(|e| e.brain.clone())
    };
    settings_from_override(configured, base, share_apps)
}

/// Resolve `agent-devil`'s `(Settings, Option<key>)` (own override, else Black Cat's active brain).
pub fn resolve_reviewer_brain(app: &AppHandle, mem: &Memory) -> Result<(Settings, Option<String>), String> {
    let base = mode::active(app, mem).1;
    let share_apps = base.as_ref().map(|s| s.share_apps).unwrap_or(true);
    let configured = load_team_config(app).devil;
    settings_from_override(configured, base, share_apps)
}

pub fn settings_from_override(
    ov: Option<BrainOverride>,
    fallback: Option<Settings>,
    share_apps: bool,
) -> Result<(Settings, Option<String>), String> {
    let settings = match ov {
        Some(raw) => {
            let norm = raw.normalized()?;
            Settings {
                provider: norm.provider,
                base_url: norm.base_url,
                model: norm.model,
                share_apps,
            }
        }
        None => fallback.ok_or("no brain is set up yet")?,
    };
    let key = secrets::get(&settings.provider);
    if key.is_none() && mode::needs_key(&settings.provider) {
        return Err(format!("provider '{}' ຍັງບໍ່ມີ API key (ກະລຸນາໃສ່ໃນ Settings → ສະໝອງ)", settings.provider));
    }
    if let Some(k) = Kind::from_id(&settings.provider) {
        if agent_cli::program(k).is_none() {
            return Err(format!("{} ຍັງບໍ່ໄດ້ຕິດຕັ້ງໃນເຄື່ອງ", k.name()));
        }
    }
    Ok((settings, key))
}

pub fn providers_status() -> Vec<ProviderStatus> {
    let catalog: &[(&str, &str, &str)] = &[
        ("antigravity", "Google Antigravity (CLI)", "subscription"),
        ("gemini-cli", "Google Gemini (CLI)", "subscription"),
        ("claude-cli", "Claude (Claude Code CLI)", "subscription"),
        ("codex-cli", "ChatGPT (Codex CLI)", "subscription"),
        ("anthropic", "Anthropic (Claude API)", "api"),
        ("openai", "OpenAI API", "api"),
        ("gemini", "Google Gemini API", "api"),
        ("openrouter", "OpenRouter", "api"),
        ("nvidia", "NVIDIA NIM", "api"),
        ("nous", "Nous Research", "api"),
        ("ollama", "Ollama (Local)", "local"),
        ("lmstudio", "LM Studio (Local)", "local"),
    ];
    catalog
        .iter()
        .map(|(id, label, kind)| {
            let ready = match Kind::from_id(id) {
                Some(k) => agent_cli::program(k).is_some(),
                None if mode::needs_key(id) => secrets::get(id).is_some(),
                None => true,
            };
            ProviderStatus {
                provider: (*id).into(),
                label: (*label).into(),
                base_url: default_base_url(id).unwrap_or_default().into(),
                default_model: default_model_for(id).into(),
                kind,
                ready,
            }
        })
        .collect()
}

/// Apply `configure_team_agent` tool updates (builtin role, `devil`, or custom agent).
pub fn configure_from_tool(
    app: &AppHandle,
    agent_id: &str,
    provider: &str,
    base_url: &str,
    model: &str,
    tools_mode: Option<&str>,
    reset_brain: bool,
) -> Result<String, String> {
    let raw_id = agent_id.trim();
    if raw_id.is_empty() {
        return Err("ກະລຸນາລະບຸ id ຂອງ agent".into());
    }
    let brain_opt = if reset_brain {
        None
    } else if !provider.trim().is_empty() {
        let b = BrainOverride {
            provider: provider.into(),
            base_url: base_url.into(),
            model: model.into(),
        }
        .normalized()?;
        if mode::needs_key(&b.provider) && secrets::get(&b.provider).is_none() {
            return Err(format!("provider '{}' ຍັງບໍ່ມີ API key ໃນ Keychain", b.provider));
        }
        Some(b)
    } else {
        None
    };

    if raw_id.eq_ignore_ascii_case("devil") {
        let mut cfg = load_team_config(app);
        cfg.devil = brain_opt.clone();
        save_team_config(app, cfg)?;
        return Ok(match brain_opt {
            Some(b) => format!("Updated agent-devil critic model to {}/{}.", b.provider, b.model),
            None => "Reset agent-devil to follow Black Cat's active brain.".into(),
        });
    }

    if let Some(builtin) = Agent::from_id(raw_id) {
        let mut cfg = load_team_config(app);
        let mut entry = cfg.builtins.get(builtin.id()).cloned().unwrap_or_else(|| TeamAgentConfig {
            brain: None,
            tools_mode: tools_mode_for(app, builtin.id(), None),
        });
        if reset_brain || !provider.trim().is_empty() {
            entry.brain = brain_opt.clone();
        }
        if let Some(tm) = tools_mode.filter(|s| !s.trim().is_empty()) {
            entry.tools_mode = ToolsMode::from_str_opt(tm);
        }
        cfg.builtins.insert(builtin.id().into(), entry.clone());
        save_team_config(app, cfg)?;
        let model_desc = entry.brain.as_ref().map(|b| format!("{}/{}", b.provider, b.model)).unwrap_or_else(|| "default (main brain)".into());
        return Ok(format!(
            "Updated built-in agent '{}' -> model: {}, tools: {}.",
            builtin.id(),
            model_desc,
            entry.tools_mode.as_str()
        ));
    }

    let Some(mut custom_agent) = custom::find(app, raw_id) else {
        return Err(format!("unknown agent '{raw_id}'"));
    };
    if reset_brain || !provider.trim().is_empty() {
        custom_agent.brain = brain_opt;
    }
    if let Some(tm) = tools_mode.filter(|s| !s.trim().is_empty()) {
        custom_agent.tools_mode = ToolsMode::from_str_opt(tm);
    }
    let cid = custom_agent.id.clone();
    let model_desc = custom_agent
        .brain
        .as_ref()
        .map(|b| format!("{}/{}", b.provider, b.model))
        .unwrap_or_else(|| "default (main brain)".into());
    let tmode = custom_agent.tools_mode.as_str().to_string();
    custom::save_agent(app, custom_agent)?;
    Ok(format!("Updated custom agent '{cid}' -> model: {model_desc}, tools: {tmode}."))
}

/// Concise team configuration block for `system_memory` so Black Cat sees each
/// agent's assigned model and ready providers on this computer.
pub fn team_prompt_block(app: &AppHandle) -> String {
    let cfg = load_team_config(app);
    let mut lines = Vec::new();
    for a in [Agent::Dev, Agent::Design, Agent::Creative, Agent::Research, Agent::Test] {
        let entry = cfg.builtins.get(a.id());
        let model_s = entry
            .and_then(|e| e.brain.as_ref())
            .map(|b| format!("{}/{}", b.provider, b.model))
            .unwrap_or_else(|| "main brain".into());
        let tm = entry.map(|e| e.tools_mode).unwrap_or_else(|| {
            if matches!(a, Agent::Dev | Agent::Test) { ToolsMode::Balanced } else { ToolsMode::Research }
        });
        lines.push(format!("- {} ({}): model={}, tools={}", a.id(), a.label(), model_s, tm.as_str()));
    }
    let devil_s = cfg
        .devil
        .as_ref()
        .map(|b| format!("{}/{}", b.provider, b.model))
        .unwrap_or_else(|| "main brain".into());
    lines.push(format!("- devil (quality critic): model={devil_s}"));

    let ready: Vec<String> = providers_status()
        .into_iter()
        .filter(|p| p.ready)
        .map(|p| p.provider)
        .collect();
    format!(
        "<team_models>\nBuilt-in team & critic models (you can configure with configure_team_agent or override per dispatch):\n{}\nReady providers: {}\n</team_models>",
        lines.join("\n"),
        ready.join(", ")
    )
}

#[tauri::command]
pub fn team_config_get(app: AppHandle) -> TeamConfig {
    load_team_config(&app)
}

#[tauri::command]
pub fn team_config_save(app: AppHandle, config: TeamConfig) -> Result<TeamConfig, String> {
    save_team_config(&app, config)
}

#[tauri::command]
pub fn team_providers_status() -> Vec<ProviderStatus> {
    providers_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_tools_never_include_danger_or_screen_tools() {
        for agent in [Agent::Dev, Agent::Design, Agent::Creative, Agent::Research, Agent::Test] {
            for has_proj in [false, true] {
                for tm in [ToolsMode::Research, ToolsMode::Balanced] {
                    let list = tools_for_agent(agent, tm, has_proj);
                    for forbidden in [
                        "run_terminal", "delete_file", "power", "click", "click_element",
                        "type_text", "press_keys", "scroll", "drag", "screenshot", "plan_task",
                        "remember", "forget", "dispatch_agent",
                    ] {
                        assert!(!list.contains(&forbidden), "forbidden tool {forbidden} in {:?}", agent);
                    }
                }
            }
        }
        assert!(tools_for_agent(Agent::Dev, ToolsMode::Balanced, true).contains(&"write_file"));
        assert!(tools_for_agent(Agent::Dev, ToolsMode::Balanced, true).contains(&"project_read"));
    }

    #[test]
    fn resolves_default_urls_and_models_for_overrides() {
        let norm = BrainOverride {
            provider: "OPENAI".into(),
            base_url: "".into(),
            model: "gpt-5.4".into(),
        }
        .normalized()
        .unwrap();
        assert_eq!(norm.provider, "openai");
        assert_eq!(norm.base_url, "https://api.openai.com/v1");
        assert_eq!(norm.model, "gpt-5.4");
    }
}
