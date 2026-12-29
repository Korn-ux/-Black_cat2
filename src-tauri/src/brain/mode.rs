//! Two modes, to keep API costs down:
//! - Normal (budget): a cheap model, only the everyday tools, a shorter
//!   history, no screen control. If asked for more, she offers High mode.
//! - High: the model the user picked for hard work, every tool, full history.
//!
//! Each mode has its own provider + model (+ key, by provider, in the
//! keychain). High is the old single "brain" setting; Normal is
//! "brain_normal". The current mode is "brain_mode". Safety rules are the
//! same in both modes.
//!
//! A monthly-plan brain (Claude Code / Codex / Antigravity CLI) has no modes:
//! it costs nothing per message, so it always gets every tool, the full
//! history and no budget, and the chat hides the mode switch.

use super::commands::{brain_settings, BrainState};
use super::memory::Memory;
use super::usage::{self, Usage};
use super::{secrets, Settings, ToolSpec};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

pub const NORMAL_KEY: &str = "brain_normal";
pub const MODE_KEY: &str = "brain_mode";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    #[default]
    Normal,
    High,
}

/// Tools offered in Normal mode: everyday things, no screen, files or terminal.
pub const NORMAL_TOOLS: &[&str] = &[
    "get_time",
    "open_website",
    "search_youtube",
    "get_news",
    "media_control",
    "volume",
    "open_app",
    "list_notes",
    "read_note",
    "search_notes",
    "save_note",
    "remember",
    "forget",
    "dispatch_agent",
    "agent_jobs",
    "read_skill",
];

/// History messages sent per request.
pub fn history_len(tier: Tier) -> usize {
    match tier {
        Tier::Normal => 10,
        Tier::High => super::memory::WINDOW,
    }
}

/// Normal mode until the user saves their own choice.
pub fn default_normal() -> Settings {
    Settings {
        provider: "gemini".into(),
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(),
        model: "gemini-3.5-flash-lite".into(),
        share_apps: true,
    }
}

/// Cloud providers need a key; local servers and custom endpoints may not.
pub fn needs_key(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai" | "openrouter" | "nvidia" | "gemini" | "nous")
}

/// Normal-mode settings: the saved ones; else the default, unless the default
/// can't work (no Gemini key) and High is set up, then High's.
pub fn pick_normal(saved: Option<Settings>, default_has_key: bool, high: Option<Settings>) -> Option<Settings> {
    if saved.is_some() {
        return saved;
    }
    if default_has_key || high.is_none() {
        return Some(default_normal());
    }
    high
}

pub fn tier(app: &AppHandle) -> Tier {
    crate::settings::load(app, MODE_KEY).unwrap_or_default()
}

pub fn settings_for(app: &AppHandle, mem: &Memory, tier: Tier) -> Option<Settings> {
    let high = brain_settings(app, mem);
    match tier {
        Tier::High => high,
        Tier::Normal => pick_normal(
            crate::settings::load(app, NORMAL_KEY),
            secrets::get(&default_normal().provider).is_some(),
            high,
        ),
    }
}

fn is_plan(s: &Option<Settings>) -> bool {
    s.as_ref().is_some_and(|s| super::agent_cli::is_subscription(&s.provider))
}

/// Which brain answers: a plan set as the brain wins over the mode switch
/// (and runs as High: every tool, full history); a plan picked for Normal
/// mode is treated the same. `normal` is only asked for when needed.
pub fn effective(tier: Tier, high: Option<Settings>, normal: impl FnOnce() -> Option<Settings>) -> (Tier, Option<Settings>) {
    if is_plan(&high) {
        return (Tier::High, high);
    }
    match tier {
        Tier::High => (Tier::High, high),
        Tier::Normal => {
            let n = normal();
            (if is_plan(&n) { Tier::High } else { Tier::Normal }, n)
        }
    }
}

/// The current mode and its settings.
pub fn active(app: &AppHandle, mem: &Memory) -> (Tier, Option<Settings>) {
    effective(tier(app), brain_settings(app, mem), || settings_for(app, mem, Tier::Normal))
}

/// The brain is a monthly plan: no modes, no budget.
pub fn plan_active(app: &AppHandle, mem: &Memory) -> bool {
    is_plan(&active(app, mem).1)
}

pub fn save_for(app: &AppHandle, tier: Tier, settings: &Settings) -> Result<(), String> {
    crate::settings::save(app, if tier == Tier::High { "brain" } else { NORMAL_KEY }, settings)
}

// ------------------------------------------------------------------ tools

pub const SUGGEST_TOOL: &str = "suggest_high_mode";

/// Only in Normal mode: lets her offer the switch instead of failing.
fn suggest_spec() -> ToolSpec {
    ToolSpec {
        name: SUGGEST_TOOL.into(),
        description: "Normal (budget) mode can't do this request: it needs screen control, clicking, typing, files, \
                      the terminal or a long hard task. Shows the user a button to switch to High mode. Call it once, \
                      then tell the user in one short sentence why."
            .into(),
        schema: serde_json::json!({
            "type": "object",
            "properties": { "reason": { "type": "string", "description": "Why High mode is needed, in the user's language, a few words." } },
            "required": ["reason"],
        }),
    }
}

/// The tools for this mode, in the catalog's fixed order.
pub fn tools_for(tier: Tier, offered: Vec<ToolSpec>) -> Vec<ToolSpec> {
    match tier {
        Tier::High => offered,
        Tier::Normal => {
            let mut t: Vec<ToolSpec> = offered.into_iter().filter(|s| NORMAL_TOOLS.contains(&s.name.as_str())).collect();
            t.push(suggest_spec());
            t
        }
    }
}

/// Added to the memory block in Normal mode.
pub const NORMAL_NOTE: &str = "## Mode\nYou are in Normal (budget) mode: only everyday tools are available. \
If the user asks for something that needs controlling the screen, clicking, typing into apps, files, the terminal \
or a long multi-step job, call suggest_high_mode once and say in one sentence that High mode (🔴) can do it. \
Don't pretend to do it.";

// ------------------------------------------------------------------ spend

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Spend {
    /// USD for the requests whose price is known.
    pub cost: f64,
    pub tokens: u64,
    /// Some requests used models with no known price (cost is a floor).
    pub unpriced: bool,
}

/// Add up rows (ts, provider, model, usage) at or after `since`.
pub fn spend(rows: &[(i64, String, String, Usage)], since: i64) -> Spend {
    let mut s = Spend::default();
    for (ts, provider, model, u) in rows.iter().filter(|r| r.0 >= since) {
        let _ = ts;
        s.tokens += u.input + u.output + u.cache_read + u.cache_write;
        match usage::cost_for(provider, model, u) {
            Some(c) => s.cost += c,
            None => s.unpriced = true,
        }
    }
    s
}

// ------------------------------------------------------------------ budget

pub const BUDGET_KEY: &str = "brain_budget";

/// Monthly spending limit for High mode (estimated, known prices only).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Budget {
    /// USD per month; 0 = no limit.
    pub monthly: f64,
    /// Month (its first second) already warned about at 80 %.
    pub warned_month: i64,
    /// Month in which the user chose to keep using High mode past the limit.
    pub override_month: i64,
}

impl Default for Budget {
    fn default() -> Self {
        Self { monthly: 5.0, warned_month: 0, override_month: 0 }
    }
}

#[derive(Debug, PartialEq)]
pub enum BudgetCheck {
    Ok,
    /// Past 80 %, first time this month: (spent, limit).
    Warn(f64, f64),
    /// At or past the limit and not overridden: (spent, limit).
    Over(f64, f64),
}

pub fn check(b: &Budget, spent: f64, month: i64) -> BudgetCheck {
    if b.monthly <= 0.0 {
        return BudgetCheck::Ok;
    }
    if spent >= b.monthly {
        return if b.override_month == month { BudgetCheck::Ok } else { BudgetCheck::Over(spent, b.monthly) };
    }
    if spent >= 0.8 * b.monthly && b.warned_month != month {
        return BudgetCheck::Warn(spent, b.monthly);
    }
    BudgetCheck::Ok
}

pub fn budget(app: &AppHandle) -> Budget {
    crate::settings::load(app, BUDGET_KEY).unwrap_or_default()
}

/// First second of this month in UTC: only when the UI didn't say (it knows
/// the local time zone).
pub fn utc_month_start(now: i64) -> i64 {
    // Day of the month from days since 1970 (H. Hinnant's civil calendar).
    let days = now.div_euclid(86_400);
    let z = days + 719_468;
    let doe = z - z.div_euclid(146_097) * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    (days - (day - 1)) * 86_400
}

fn month_or_now(month_start: Option<i64>) -> i64 {
    month_start.unwrap_or_else(|| utc_month_start(usage::now_secs() as i64))
}

fn month_spend(mem: &Memory, month: i64) -> f64 {
    mem.usage_since(month).map(|rows| spend(&rows, month).cost).unwrap_or(0.0)
}

/// Before a High-mode message: past the limit she drops to Normal (and says
/// so); near it she warns once a month. Returns a notice for the user.
pub fn enforce(app: &AppHandle, mem: &Memory, month_start: Option<i64>) -> Option<String> {
    if tier(app) != Tier::High || plan_active(app, mem) {
        return None;
    }
    let month = month_or_now(month_start);
    let mut b = budget(app);
    match check(&b, month_spend(mem, month), month) {
        BudgetCheck::Ok => None,
        BudgetCheck::Warn(spent, limit) => {
            b.warned_month = month;
            let _ = crate::settings::save(app, BUDGET_KEY, &b);
            Some(format!("⚠ ໂມດລະດັບສູງ: ເດືອນນີ້ໃຊ້ໄປແລ້ວປະມານ ${spent:.2} ຈາກງົບ ${limit:.2}"))
        }
        BudgetCheck::Over(spent, limit) => {
            let _ = set(app, Tier::Normal);
            Some(format!(
                "💸 ເດືອນນີ້ໃຊ້ຮອດງົບແລ້ວ (ປະມານ ${spent:.2} / ${limit:.2}) ເລີຍກັບມາໂມດປົກກະຕິ. \
                 ຢາກໃຊ້ໂມດສູງຕໍ່ ກົດ 🔴 ແລ້ວຢືນຢັນ, ຫຼື ປ່ຽນງົບໃນ ຕັ້ງຄ່າ → ສະໝອງ."
            ))
        }
    }
}

// ------------------------------------------------------------------ commands

#[derive(Serialize)]
pub struct ModeView {
    mode: Tier,
    normal: Option<Settings>,
    high: Option<Settings>,
    today: Spend,
    month: Spend,
    budget: Budget,
    /// This month is past the limit (and not overridden): High mode needs a yes.
    over_budget: bool,
    /// The brain is a monthly plan: no mode switch to show.
    plan: bool,
}

/// Current mode, both modes' models, and spending since local midnight and
/// the 1st of the month (the UI passes both as unix seconds).
#[tauri::command]
pub fn brain_mode_get(app: AppHandle, state: State<'_, BrainState>, day_start: i64, month_start: i64) -> Result<ModeView, String> {
    let mem = state.mem();
    let rows = mem.usage_since(month_start.min(day_start)).map_err(|e| e.to_string())?;
    let month = spend(&rows, month_start);
    let budget = budget(&app);
    let over_budget = matches!(check(&budget, month.cost, month_start), BudgetCheck::Over(..));
    Ok(ModeView {
        mode: tier(&app),
        normal: settings_for(&app, &mem, Tier::Normal),
        high: settings_for(&app, &mem, Tier::High),
        today: spend(&rows, day_start),
        month,
        budget,
        over_budget,
        plan: plan_active(&app, &mem),
    })
}

/// Switch mode; every window and the tray hear about it. Into High mode past
/// this month's limit fails with "over_budget" unless `past_budget` (the user
/// said yes), which then holds for the rest of the month.
#[tauri::command]
pub fn brain_mode_set(
    app: AppHandle,
    state: State<'_, BrainState>,
    mode: Tier,
    month_start: Option<i64>,
    past_budget: Option<bool>,
) -> Result<(), String> {
    if mode == Tier::High {
        let month = month_or_now(month_start);
        let mut b = budget(&app);
        if matches!(check(&b, month_spend(&state.mem(), month), month), BudgetCheck::Over(..)) {
            if !past_budget.unwrap_or(false) {
                return Err("over_budget".into());
            }
            b.override_month = month;
            crate::settings::save(&app, BUDGET_KEY, &b)?;
        }
    }
    set(&app, mode)
}

/// Monthly limit for High mode, in USD (0 = none).
#[tauri::command]
pub fn brain_budget_set(app: AppHandle, monthly: f64) -> Result<(), String> {
    let mut b = budget(&app);
    b.monthly = if monthly.is_finite() { monthly.max(0.0) } else { 0.0 };
    crate::settings::save(&app, BUDGET_KEY, &b)?;
    let _ = app.emit("brain-mode", tier(&app));
    Ok(())
}

/// The tray's checkbox is a deliberate choice, so it may go past the limit.
pub fn tray_toggle(app: &AppHandle) {
    if plan_active(app, &app.state::<BrainState>().mem()) {
        return sync_tray(app);
    }
    let next = if tier(app) == Tier::High { Tier::Normal } else { Tier::High };
    if next == Tier::High {
        let month = month_or_now(None);
        let mut b = budget(app);
        b.override_month = month;
        let _ = crate::settings::save(app, BUDGET_KEY, &b);
    }
    if let Err(e) = set(app, next) {
        eprintln!("mode: {e}");
    }
}

pub fn set(app: &AppHandle, mode: Tier) -> Result<(), String> {
    crate::settings::save(app, MODE_KEY, &mode)?;
    sync_tray(app);
    let _ = app.emit("brain-mode", mode);
    Ok(())
}

/// The tray's "High mode" checkbox: ticked in High, greyed out for a plan.
pub fn sync_tray(app: &AppHandle) {
    let Some(item) = app.try_state::<crate::HighModeItem>() else { return };
    let plan = app.try_state::<BrainState>().is_some_and(|s| plan_active(app, &s.mem()));
    let _ = item.0.set_enabled(!plan);
    let _ = item.0.set_checked(!plan && tier(app) == Tier::High);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> ToolSpec {
        ToolSpec { name: name.into(), description: String::new(), schema: serde_json::json!({}) }
    }

    #[test]
    fn normal_mode_offers_everyday_tools_and_the_switch() {
        let all: Vec<ToolSpec> = crate::tools::catalog::TOOLS.iter().map(|t| t.spec()).collect();
        let normal: Vec<String> = tools_for(Tier::Normal, all.clone()).into_iter().map(|s| s.name).collect();
        for gone in ["screenshot", "click", "type_text", "run_terminal", "write_file", "read_file", "plan_task"] {
            assert!(!normal.iter().any(|n| n == gone), "{gone} offered in Normal");
        }
        assert!(normal.iter().any(|n| n == "get_news"));
        assert_eq!(normal.last().map(String::as_str), Some(SUGGEST_TOOL));
        // Every Normal tool is a real catalog tool.
        for n in NORMAL_TOOLS {
            assert!(all.iter().any(|s| s.name == *n), "{n} not in the catalog");
        }
        let high = tools_for(Tier::High, all.clone());
        assert_eq!(high.len(), all.len());
        assert!(!high.iter().any(|s| s.name == SUGGEST_TOOL));
        // Tools the user switched off stay off in Normal too.
        let some = tools_for(Tier::Normal, vec![spec("click"), spec("get_time")]);
        assert_eq!(some.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["get_time", SUGGEST_TOOL]);
    }

    #[test]
    fn normal_settings_fall_back_sensibly() {
        let mine = Settings { provider: "ollama".into(), base_url: "x".into(), model: "qwen3".into(), share_apps: true };
        let high = Settings { provider: "anthropic".into(), base_url: "y".into(), model: "claude".into(), share_apps: true };
        assert_eq!(pick_normal(Some(mine.clone()), false, Some(high.clone())).unwrap().model, "qwen3");
        assert_eq!(pick_normal(None, true, Some(high.clone())).unwrap().model, "gemini-3.5-flash-lite");
        // No Gemini key: use the brain that is set up rather than one that can't answer.
        assert_eq!(pick_normal(None, false, Some(high)).unwrap().model, "claude");
        assert_eq!(pick_normal(None, false, None).unwrap().provider, "gemini");
    }

    #[test]
    fn a_plan_brain_has_no_modes() {
        let set = |provider: &str| Some(Settings { provider: provider.into(), base_url: String::new(), model: "m".into(), share_apps: true });
        // A plan as the brain wins in either mode, and runs with every tool.
        for t in [Tier::Normal, Tier::High] {
            let (tier, s) = effective(t, set("codex-cli"), || set("gemini"));
            assert_eq!((tier, s.unwrap().provider.as_str()), (Tier::High, "codex-cli"));
        }
        // A plan picked for Normal mode also gets every tool.
        assert_eq!(effective(Tier::Normal, set("anthropic"), || set("claude-cli")).0, Tier::High);
        // API brains keep their modes.
        let (tier, s) = effective(Tier::Normal, set("anthropic"), || set("gemini"));
        assert_eq!((tier, s.unwrap().provider.as_str()), (Tier::Normal, "gemini"));
        assert_eq!(effective(Tier::High, set("anthropic"), || panic!("Normal not needed")).0, Tier::High);
        assert!(is_plan(&set("antigravity")) && !is_plan(&set("ollama")) && !is_plan(&None));
    }

    #[test]
    fn spend_adds_up_by_period_and_flags_unknown_prices() {
        let u = Usage { input: 1_000_000, ..Default::default() };
        let rows = vec![
            (100, "gemini".to_string(), "gemini-3.5-flash-lite".to_string(), u),
            (200, "lmstudio".to_string(), "google/gemma-4-e4b".to_string(), u),
            (300, "openrouter".to_string(), "mystery".to_string(), u),
        ];
        let all = spend(&rows, 0);
        assert!((all.cost - 0.30).abs() < 1e-9);
        assert_eq!(all.tokens, 3_000_000);
        assert!(all.unpriced);
        let late = spend(&rows, 150);
        assert_eq!(late.cost, 0.0);
        assert!(late.unpriced);
        assert_eq!(spend(&rows, 250).tokens, 1_000_000);
        assert_eq!(history_len(Tier::Normal), 10);
        assert_eq!(serde_json::to_string(&Tier::High).unwrap(), "\"high\"");
    }

    #[test]
    fn budget_warns_once_then_stops_unless_overridden() {
        let month = 1_000;
        let b = Budget { monthly: 5.0, warned_month: 0, override_month: 0 };
        assert_eq!(check(&b, 1.0, month), BudgetCheck::Ok);
        assert_eq!(check(&b, 4.2, month), BudgetCheck::Warn(4.2, 5.0));
        let warned = Budget { warned_month: month, ..b.clone() };
        assert_eq!(check(&warned, 4.5, month), BudgetCheck::Ok);
        // A new month warns again.
        assert_eq!(check(&warned, 4.5, month + 1), BudgetCheck::Warn(4.5, 5.0));
        assert_eq!(check(&warned, 5.0, month), BudgetCheck::Over(5.0, 5.0));
        let yes = Budget { override_month: month, ..warned.clone() };
        assert_eq!(check(&yes, 9.0, month), BudgetCheck::Ok);
        assert_eq!(check(&yes, 9.0, month + 1), BudgetCheck::Over(9.0, 5.0));
        // 0 = no limit.
        assert_eq!(check(&Budget { monthly: 0.0, ..b }, 99.0, month), BudgetCheck::Ok);
        assert_eq!(Budget::default().monthly, 5.0);
    }

    #[test]
    fn utc_month_start_finds_the_first() {
        let t = |s: &str| usage::parse_rfc3339(s).unwrap() as i64;
        assert_eq!(utc_month_start(t("2026-11-18T09:30:00Z")), t("2026-11-01T00:00:00Z"));
        assert_eq!(utc_month_start(t("2026-11-01T00:00:00Z")), t("2026-11-01T00:00:00Z"));
        assert_eq!(utc_month_start(t("2028-02-29T23:59:59Z")), t("2028-02-01T00:00:00Z"));
        assert_eq!(utc_month_start(t("2027-01-01T00:00:01Z")), t("2027-01-01T00:00:00Z"));
    }
}
