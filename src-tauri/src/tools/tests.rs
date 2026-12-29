use super::*;

#[test]
fn levels_cap_the_mode() {
    assert_eq!(clamp(Level::Safe, Mode::Auto), Mode::Auto);
    assert_eq!(clamp(Level::Ask, Mode::Auto), Mode::Ask);
    assert_eq!(clamp(Level::Danger, Mode::Auto), Mode::Ask);
    assert_eq!(clamp(Level::Danger, Mode::Off), Mode::Off);
}

#[test]
fn dangerous_tools_start_off_and_ask_when_enabled() {
    let mut s = ToolSettings::default();
    let term = catalog::find("run_terminal").unwrap();
    assert_eq!(s.mode(term), Mode::Off);
    s.modes.insert("run_terminal".into(), Mode::Auto); // even a hand-edited file can't skip asking
    assert_eq!(s.mode(term), Mode::Ask);
    assert_eq!(s.mode(catalog::find("open_website").unwrap()), Mode::Auto);
    assert_eq!(s.mode(catalog::find("screenshot").unwrap()), Mode::Ask);
}

#[test]
fn only_read_only_ask_tools_can_be_allowed_for_the_session() {
    for name in catalog::SESSION_OK {
        let tool = catalog::find(name).unwrap_or_else(|| panic!("{name} is not a tool"));
        assert_eq!(tool.level, Level::Ask, "{name}");
    }
    for never in ["write_file", "install_skill", "forget", "save_note", "click", "type_text", "press_keys", "screenshot", "run_terminal", "delete_file", "power"] {
        assert!(!catalog::SESSION_OK.contains(&never), "{never} changes things or shows the whole screen");
    }
}

#[test]
fn an_approved_task_covers_screen_tools_only() {
    for name in catalog::TASK_OK {
        let tool = catalog::find(name).unwrap_or_else(|| panic!("{name} is not a tool"));
        assert_eq!(tool.level, Level::Ask, "{name}");
    }
    for never in ["plan_task", "write_file", "install_skill", "forget", "save_note", "read_file", "run_terminal", "delete_file", "power"] {
        assert!(!catalog::TASK_OK.contains(&never), "{never} must keep asking");
    }
    assert_eq!(catalog::find("plan_task").unwrap().level, Level::Ask);
}

#[test]
fn new_tools_have_the_agreed_levels() {
    let level = |n| catalog::find(n).unwrap().level;
    for n in ["list_notes", "read_note", "search_notes", "remember", "dispatch_agent", "agent_jobs"] {
        assert_eq!(level(n), Level::Safe, "{n}");
    }
    for n in ["read_file", "list_folder", "write_file", "install_skill", "forget", "save_note", "read_window", "list_windows", "fetch_url"] {
        assert_eq!(level(n), Level::Ask, "{n}");
    }
    let d = describe("write_file", &json!({ "path": "~\\a.py", "overwrite": true }));
    assert!(d.contains("⚠"), "{d}");
}

#[test]
fn offered_tools_skip_disabled_ones() {
    let st = ToolState::new(std::env::temp_dir().join("mv-tools-test.jsonl"), ToolSettings::default());
    let names: Vec<String> = st.offered().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"open_website".to_string()));
    assert!(!names.contains(&"run_terminal".to_string()));
    assert!(!names.contains(&"delete_file".to_string()));
}

#[test]
fn the_testers_tools_are_never_offered_to_her() {
    let st = ToolState::new(std::env::temp_dir().join("mv-tools-test.jsonl"), ToolSettings::default());
    let names: Vec<String> = st.offered().into_iter().map(|t| t.name).collect();
    for t in catalog::TEAM_ONLY {
        assert!(!names.contains(&t.to_string()), "{t} offered to Black Cat");
    }
    let tester: Vec<String> = st.offered_for(&["run_check", "probe_url", "get_news"]).into_iter().map(|t| t.name).collect();
    assert_eq!(tester, ["get_news", "run_check", "probe_url"]);
    assert!(!catalog::SESSION_OK.iter().any(|t| catalog::TEAM_ONLY.contains(t)), "no 'allow until the app closes' for them");
}

#[test]
fn describes_calls_in_words() {
    assert_eq!(describe("open_website", &json!({ "url": "https://youtube.com" })), "ເປີດເວັບໄຊ: https://youtube.com");
    assert_eq!(describe("click", &json!({ "x": 10.4, "y": 20, "double": true })), "ຄລິກເມົາສ໌: (10, 20) ×2");
    assert_eq!(describe("screenshot", &json!({})), "ເບິ່ງໜ້າຈໍ");
}

#[test]
fn stop_shortcuts_are_recognized() {
    assert!(is_stop_shortcut(&"Ctrl+Alt+P".parse().unwrap()));
    assert!(is_stop_shortcut(&"Escape".parse().unwrap()));
    assert!(!is_stop_shortcut(&"Ctrl+Alt+Space".parse().unwrap()));
}
