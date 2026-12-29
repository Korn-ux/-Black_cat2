# Privacy

Black Cat has no account, no server of its own, no analytics and no telemetry. It talks to the internet only for the things listed below.

## What leaves your computer

| Where | When | What is sent |
|---|---|---|
| **The AI provider you pick** (Anthropic, OpenAI, Google Gemini, Nous Portal, OpenRouter, NVIDIA, or a custom server) | Every message | Your message, the last 20 messages, the conversation summary, your `memories.md` and `personality.md`, the local time, and the names of open apps (only if "share open apps" is on). Pictures and files you attach to a message (a document goes as its text). When you allow a tool: its result, e.g. a screenshot, a window's text, a file's text, news headlines. |
| **Your monthly plan, through its own CLI** (Claude Code, Codex) | Every message, if you pick one of these | The same text as above, handed to the CLI on your computer, which sends it to Anthropic or OpenAI under that account's terms. The CLI runs with its own tools switched off, in an empty temporary folder that is deleted afterwards. |
| Nothing (local AI) | If you pick **Ollama** or **LM Studio** | Everything stays on your computer. |
| **ElevenLabs** | Only if you turn on ElevenLabs voices | The text she speaks. |
| **Google Gemini (speech)** | When she speaks a Lao sentence and "Lao voice: Gemini" is on (the default, once a Gemini key is saved) | The Lao sentence she is about to say, sent with your Gemini key to Gemini TTS. On Google's free tier, Google may use it to improve its products. Turn it off in Settings → Voice → Lao voice; Lao then stays as text. |
| **Google Gemini (hearing)** | Each time you speak (talk key or call) while "Hear Lao with: Gemini" is on (the default, once a Gemini key is saved) | The recording of what you just said, sent with your Gemini key to Gemini to be written down as text. On Google's free tier, Google may use it to improve its products. Turn it off in Settings → Voice → Hear Lao with; the on-device model then hears everything (it handles Lao poorly). |
| **GitHub** (sherpa-onnx releases) | The first time a voice feature is used | A download request for the speech models. Nothing about you. Each file is checked against a pinned SHA-256. |
| **News sites** (your feeds in Settings → ຂ່າວ) | When you ask for the news | A normal request for the feed. |
| **OpenRouter** | Settings → Usage, with OpenRouter selected | Your key, to read your remaining credit. |
| **Websites you ask her to open** | When you ask | They open in your own browser, as if you had clicked a link. |

Speech recognition runs **on your computer** unless "Hear Lao with: Gemini" is on (see the table): then each recording goes to Gemini, and the on-device model is used only when Gemini fails. The microphone is only used while you hold the talk key or are in a call.

Each AI provider handles what it receives under its own privacy policy. Pick a local model if nothing should leave your computer.

## What is stored, and where

All on your computer:

| What | Where |
|---|---|
| Saved chats (messages, the paths of files you attached (not their content), a summary per chat, and for each reply the tool steps and the paths of files she wrote), token usage | `%APPDATA%\com.blackcat.app\memory.db` |
| What she remembers about you | `%APPDATA%\com.blackcat.app\memories.md` |
| Her personality | `%APPDATA%\com.blackcat.app\personality.md` |
| Settings, tool permissions, news feeds | `%APPDATA%\com.blackcat.app\settings.json` |
| Tool log | `%APPDATA%\com.blackcat.app\tool-log.jsonl` |
| Reply timings (sizes and milliseconds only, no message text) | `%APPDATA%\com.blackcat.app\timing.jsonl` |
| Installed skills, speech models | `%APPDATA%\com.blackcat.app\skills\`, `models\` |
| Notes / knowledge base | `Documents\Black Cat\` |
| API keys | Windows Credential Manager |

## Deleting your data

- **Chat panel → ບົດສົນທະນາ → 🗑**: one saved chat.
- **Settings → ຄວາມຈຳ → ລຶບການລົມ**: every saved chat and its summary.
- **Settings → ຄວາມຈຳ → ລຶບຄວາມຈຳທັງໝົດ**: also `memories.md` (moved to the Recycle Bin).
- **Settings → ສະໝອງ → forget key** removes an API key from the keychain.
- Uninstalling leaves your data in place; delete `%APPDATA%\com.blackcat.app\` and `Documents\Black Cat\` to remove everything.
