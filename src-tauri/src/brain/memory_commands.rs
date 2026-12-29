//! Settings → ຄວາມຈຳ: what Black Cat remembers, the conversation summary, the
//! knowledge base at a glance, and the two "forget" buttons.

use super::commands::BrainState;
use super::chats::{ChatInfo, ChatLine};
use super::memory;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
pub struct NoteCount {
    key: &'static str,
    folder: &'static str,
    count: usize,
}

#[derive(Serialize)]
pub struct MemoryView {
    facts: Vec<String>,
    summary: String,
    /// Messages kept in the conversation history.
    messages: usize,
    notes: Vec<NoteCount>,
    notes_dir: String,
}

#[tauri::command]
pub fn memory_view(app: AppHandle, state: State<'_, BrainState>) -> Result<MemoryView, String> {
    let mem = state.mem();
    mem.ensure_memories_file().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(mem.memories_path()).unwrap_or_default();
    let root = crate::tools::notes_root(&app)?;
    Ok(MemoryView {
        facts: memory::facts(&text),
        summary: mem.summary(mem.current_chat()),
        messages: mem.message_count().map_err(|e| e.to_string())?,
        notes: crate::tools::note_counts(&root).into_iter().map(|(key, folder, count)| NoteCount { key, folder, count }).collect(),
        notes_dir: root.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
pub fn memory_add(state: State<'_, BrainState>, fact: String) -> Result<String, String> {
    let mem = state.mem();
    mem.ensure_memories_file().map_err(|e| e.to_string())?;
    memory::remember(mem.memories_path(), &fact)
}

#[tauri::command]
pub fn memory_remove(state: State<'_, BrainState>, fact: String) -> Result<(), String> {
    memory::remove_fact(state.mem().memories_path(), &fact)
}

/// Forget every chat and its summary; with `everything`, memories.md
/// too (to the Recycle Bin). Notes and personality.md are never touched.
#[tauri::command]
pub fn memory_clear(state: State<'_, BrainState>, everything: bool) -> Result<(), String> {
    let mem = state.mem();
    mem.clear().map_err(|e| e.to_string())?;
    if everything {
        memory::erase(mem.memories_path())?;
    }
    Ok(())
}

#[tauri::command]
pub fn notes_open_folder(app: AppHandle) -> Result<(), String> {
    let root = crate::tools::notes_root(&app)?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    crate::tools::ensure_note_sections(&root);
    app.opener().open_path(root.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- chats (the chat panel's list)

#[derive(Serialize)]
pub struct OpenChat {
    /// 0 = a new chat with nothing saved yet.
    id: i64,
    lines: Vec<ChatLine>,
}

fn open_chat(mem: &memory::Memory, id: i64) -> Result<OpenChat, String> {
    let lines = if id == 0 { Vec::new() } else { mem.chat_lines(id).map_err(|e| e.to_string())? };
    Ok(OpenChat { id, lines })
}

/// The chat she answers in, with its messages.
#[tauri::command]
pub fn chat_current(state: State<'_, BrainState>) -> Result<OpenChat, String> {
    let mem = state.mem();
    open_chat(&mem, mem.current_chat())
}

/// Saved chats, newest first.
#[tauri::command]
pub fn chat_list(state: State<'_, BrainState>) -> Result<Vec<ChatInfo>, String> {
    state.mem().list_chats().map_err(|e| e.to_string())
}

/// Make a saved chat current (0 = start a new chat) and return its messages.
#[tauri::command]
pub fn chat_open(state: State<'_, BrainState>, id: i64) -> Result<OpenChat, String> {
    let mem = state.mem();
    mem.set_current_chat(id).map_err(|_| "ບໍ່ພົບບົດສົນທະນານີ້ ອາດຖືກລົບໄປແລ້ວ".to_string())?;
    open_chat(&mem, id)
}

/// Delete a saved chat; returns the chat that is current afterwards.
#[tauri::command]
pub fn chat_delete(state: State<'_, BrainState>, id: i64) -> Result<OpenChat, String> {
    let mem = state.mem();
    mem.delete_chat(id).map_err(|e| e.to_string())?;
    open_chat(&mem, mem.current_chat())
}

/// Give a saved chat a name; returns the name as saved.
#[tauri::command]
pub fn chat_rename(state: State<'_, BrainState>, id: i64, title: String) -> Result<String, String> {
    match state.mem().rename_chat(id, &title) {
        Ok(Some(saved)) => Ok(saved),
        Ok(None) if title.trim().is_empty() => Err("ຊື່ຫວ່າງບໍ່ໄດ້ ພິມຊື່ກ່ອນ".into()),
        Ok(None) => Err("ບໍ່ພົບບົດສົນທະນານີ້ ອາດຖືກລົບໄປແລ້ວ".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Delete one message of a chat and her answer to it; returns the chat as it is now.
#[tauri::command]
pub fn chat_delete_turn(state: State<'_, BrainState>, chat: i64, id: i64) -> Result<OpenChat, String> {
    let mem = state.mem();
    if mem.delete_turn(chat, id).map_err(|e| e.to_string())? == 0 {
        return Err("ບໍ່ພົບຂໍ້ຄວາມນີ້ ອາດຖືກລົບໄປແລ້ວ".into());
    }
    open_chat(&mem, chat)
}
