mod brain;
mod docs;
mod ledges;
mod media;
mod news;
mod perches;
mod settings;
mod smoke;
mod smoke_team;
mod skills;
mod tools;
mod voice;

use brain::commands::{self as brain_cmd, BrainState};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WindowEvent, Wry,
};

/// The tray's quiet-mode checkbox, kept so the settings window can sync it.
pub struct QuietItem(pub CheckMenuItem<Wry>);

/// The tray's now-playing tag checkbox, kept in sync with settings and the player's × button.
pub struct PlayerItem(pub CheckMenuItem<Wry>);

/// The tray's High-mode checkbox, kept in sync when the mode changes elsewhere.
pub struct HighModeItem(pub CheckMenuItem<Wry>);

/// "Quit" from her right-click menu.
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Bumped on every show/hide, so a late fallback hide can tell it's stale.
static TOGGLES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Hide: she walks into her door first (the page hides the window when done).
/// Show: she steps back out.
fn toggle_main(app: &AppHandle) {
    use std::sync::atomic::Ordering;
    let Some(w) = app.get_webview_window("main") else { return };
    let gen = TOGGLES.fetch_add(1, Ordering::SeqCst) + 1;
    if w.is_visible().unwrap_or(false) {
        let _ = app.emit_to("main", "char-exit", ());
        // If the page doesn't answer, hide anyway.
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(2500));
            if TOGGLES.load(Ordering::SeqCst) == gen {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
        });
    } else {
        show_main(app);
        let _ = app.emit_to("main", "char-enter", ());
    }
}

/// Quit from the tray: she walks into her door first (the page then calls
/// quit_app). Hidden, or the page doesn't answer: quit right away / soon.
fn quit_with_door(app: &AppHandle) {
    let visible = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    if !visible || app.emit_to("main", "char-quit", ()).is_err() {
        app.exit(0);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(3000));
        app.exit(0);
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        // Off until the user turns it on in Settings → General.
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if tools::is_stop_shortcut(shortcut) {
                        if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                            tools::stop(app);
                        }
                    } else {
                        voice::on_shortcut(app, event.state());
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            ledges::list_windows,
            ledges::window_rect,
            ledges::set_window_bounds,
            perches::list_perches,
            media::media_get,
            media::media_control,
            media::media_seek,
            brain_cmd::chat_send,
            brain::attach::attach_pick,
            brain::attach::attach_pick_folder,
            brain::attach::attach_info,
            brain::attach::attach_image,
            brain::attach::attach_video,
            brain::attach::attach_video_frames,
            brain_cmd::get_settings,
            brain::mode::brain_mode_get,
            brain::mode::brain_mode_set,
            brain::mode::brain_budget_set,
            brain_cmd::has_key,
            brain_cmd::save_settings,
            brain_cmd::brain_test,
            brain::caps::model_can_see,
            brain::caps::model_caps,
            brain_cmd::usage_get,
            brain_cmd::forget_key,
            brain_cmd::list_models,
            brain_cmd::last_reply,
            brain_cmd::reset_memory,
            brain::memory_commands::chat_current,
            brain::memory_commands::chat_list,
            brain::memory_commands::chat_open,
            brain::memory_commands::chat_delete,
            brain::memory_commands::chat_rename,
            brain::memory_commands::chat_delete_turn,
            brain::agents::run::agent_jobs_list,
            brain::agents::run::agent_job_cancel,
            brain_cmd::open_memories,
            brain_cmd::open_personality,
            brain::memory_commands::memory_view,
            brain::memory_commands::memory_add,
            brain::memory_commands::memory_remove,
            brain::memory_commands::memory_clear,
            brain::memory_commands::notes_open_folder,
            news::news_get,
            news::news_save,
            news::news_defaults,
            news::news_test,
            voice::commands::voice_get,
            voice::commands::voice_save,
            voice::commands::voice_forget_eleven_key,
            voice::commands::voice_download,
            voice::commands::voice_mics,
            voice::commands::voice_mic_check,
            voice::commands::voice_ptt_start,
            voice::commands::voice_ptt_stop,
            voice::commands::voice_stop,
            voice::commands::voice_test,
            voice::commands::call_start,
            voice::commands::call_stop,
            tools::tools_get,
            tools::tools_save,
            tools::tool_answer,
            tools::tools_stop,
            tools::tool_log_recent,
            tools::open_tool_log,
            settings::appearance_get,
            settings::character_save,
            settings::general_get,
            settings::set_quiet,
            settings::set_show_player,
            settings::finish_onboarding,
            settings::autostart_get,
            settings::autostart_set,
            settings::open_settings,
            settings::open_apps,
            quit_app,
            skills::skills_list,
            skills::skills_set_enabled,
            skills::skills_remove,
            skills::skills_install,
            skills::skills_open_folder,
            brain::accounts::plan_account,
            brain::accounts::plan_login,
            brain::accounts::plan_login_cancel,
            brain::accounts::plan_login_code,
            brain::accounts::plan_logout,
            brain::accounts::google_accounts,
            brain::accounts::google_account_switch,
            brain::accounts::google_account_add,
            brain::accounts::google_account_remove,
            brain::accounts::cli_accounts,
            brain::accounts::cli_account_switch,
            brain::accounts::cli_account_remove,
            brain::checkpoint::checkpoint_list,
            brain::checkpoint::checkpoint_dismiss,
            brain::patterns::skill_suggestions_list,
            brain::patterns::skill_suggestion_dismiss,
            brain::commands::chat_resume,
            brain::agents::run::agent_job_resume,
            brain::agents::custom::custom_agents_list,
            brain::agents::custom::custom_agent_save,
            brain::agents::custom::custom_agent_delete,
            brain::agents::models::team_config_get,
            brain::agents::models::team_config_save,
            brain::agents::models::team_providers_status,
            brain::evolution::evolution_audit,
            brain::evolution::evolution_playbook_add,
            brain::evolution::evolution_playbook_toggle,
            brain::evolution::evolution_playbook_delete,
            docs::doc_get,
            docs::doc_recent,
            docs::doc_works,
            docs::doc_focus,
            docs::doc_open_external,
            docs::doc_reveal,
            docs::doc_image_data,
            docs::doc_show,
        ])
        // Closing the settings or document window only hides it; the app lives in the tray.
        .on_window_event(|window, event| {
            if window.label() == "settings" || window.label() == docs::WINDOW {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let backup_dir = tools::notes_root(app.handle()).ok().map(|r| r.join(".backup"));
            if let Some(ref bdir) = backup_dir {
                brain::memory::restore_from_backup_if_empty(&dir, bdir);
            }
            let mut memory = brain::memory::Memory::open(&dir)?;
            if let Some(bdir) = backup_dir {
                memory.set_backup_dir(bdir);
            }
            app.manage(BrainState::new(memory));
            app.manage(docs::DocState::default());
            app.manage(brain::agents::AgentState::default());
            app.manage(brain::accounts::LoginState::default());
            voice::setup(app.handle())?;
            tools::setup(app.handle())?;
            media::setup(app.handle());
            // Updates: signed installers from the public releases repo (tauri.conf.json).
            #[cfg(desktop)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            if smoke::requested() {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let code = smoke::run(&h).await;
                    h.exit(code);
                });
            }
            let general = settings::general(app.handle());

            let open_settings = MenuItem::with_id(app, "settings", "ເປີດການຕັ້ງຄ່າ…", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "ເຊື່ອງ / ສະແດງ Black Cat", true, None::<&str>)?;
            let quiet = CheckMenuItem::with_id(app, "quiet", "ໂໝດງຽບ", true, general.quiet, None::<&str>)?;
            let show_player = CheckMenuItem::with_id(app, "show_player", "ສະແດງແທັກຟັງເພງ", true, general.show_player, None::<&str>)?;
            let high = brain::mode::tier(app.handle()) == brain::mode::Tier::High;
            let high_mode = CheckMenuItem::with_id(app, "high_mode", "ໂມດລະດັບສູງ 🔴", true, high, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let chat = MenuItem::with_id(app, "chat", "ລົມ", true, None::<&str>)?;
            let doc = MenuItem::with_id(app, "doc", "ເອກະສານທີ່ Black Cat ຂຽນ", true, None::<&str>)?;
            let stop = MenuItem::with_id(app, "hush", "ຢຸດທຸກຢ່າງ (Ctrl+Alt+P)", true, None::<&str>)?;
            let poses = Submenu::with_items(
                app,
                "ທ່າທາງ",
                true,
                &[
                    &MenuItem::with_id(app, "dance", "ເຕັ້ນ", true, None::<&str>)?,
                    &MenuItem::with_id(app, "music", "ຟັງເພງ", true, None::<&str>)?,
                    &MenuItem::with_id(app, "sleep", "ນອນ", true, None::<&str>)?,
                    &MenuItem::with_id(app, "wake", "ຕື່ນ", true, None::<&str>)?,
                ],
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "ອອກ", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_settings, &toggle, &quiet, &show_player, &high_mode, &sep1, &chat, &doc, &stop, &poses, &sep2, &quit])?;
            app.manage(QuietItem(quiet));
            app.manage(PlayerItem(show_player));
            app.manage(HighModeItem(high_mode));
            brain::mode::sync_tray(app.handle()); // greyed out when the brain is a monthly plan

            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Black Cat")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "settings" => settings::open_window(app, None),
                    "doc" => docs::doc_show(app.clone()),
                    "toggle" => toggle_main(app),
                    "quiet" => {
                        let on = !settings::general(app).quiet;
                        if let Err(e) = settings::set_quiet(app.clone(), on) {
                            eprintln!("quiet mode: {e}");
                        }
                    }
                    "show_player" => {
                        let on = !settings::general(app).show_player;
                        if let Err(e) = settings::set_show_player(app.clone(), on) {
                            eprintln!("show player: {e}");
                        }
                    }
                    "high_mode" => brain::mode::tray_toggle(app),
                    "quit" => quit_with_door(app),
                    "hush" => tools::stop(app),
                    id => {
                        // chat and poses are handled by the character window.
                        show_main(app);
                        let _ = app.emit_to("main", "tray-action", id.to_string());
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main(tray.app_handle());
                    }
                })
                .build(app)?;

            // First run: walk through setup in the settings window.
            if !general.onboarded {
                settings::open_window(app.handle(), Some("onboarding"));
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
