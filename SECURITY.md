# Security

Black Cat can act on your computer: open apps, read windows and files, click and type. This page explains what keeps that safe, and how to report a problem.

## Reporting a problem

Please report security issues privately to the developer (through the GitHub repository's private contact, or directly), not in a public issue. Say what you did, what happened, and the app version (Settings → General). You will get an answer as soon as possible.

## How permissions work

Every tool has a level, set in code and shown in **Settings → ສິດ**:

| Level | Examples | Behaviour |
|---|---|---|
| Safe | tell the time, open a website, search YouTube, read the news, media keys, volume, notes, remember | Runs right away. You can switch any of them to "ask" or "off". |
| Ask | open an app, read a window, read or write a file, screenshot, click, type, install a skill | Shows an Allow / Deny card every time. Deny is the default if you don't answer in 2 minutes. |
| Danger | run a terminal command, shut down / restart, delete a file | **Off** until you turn it on, then asks every time. Nothing can make it run without asking. |

Two shortcuts you choose yourself:

- **Allow until the app closes**, offered only for read-only tools (list windows, read a window, read a file, list a folder).
- **Approve a screen task once**: Black Cat shows the goal and the steps; after you approve, the screen tools (open app, screenshot, click, type, keys, scroll, drag) run without asking until that message is done. A "ກຳລັງຄວບຄຸມເຄື່ອງ" bar stays on screen with a Stop button.

These never skip a question:

- Buttons that **send, pay, buy, delete or sign in** (in Lao or English) ask every time, even inside an approved task. The app reads the button's name through Windows UI Automation before the click.
- Typing into a **password field** is refused. Black Cat never types passwords or makes payments.
- Files, skills, memory and danger-level tools always ask.

## Emergency stop

**Ctrl+Alt+P** (always) or **Esc** (while a task runs) stops every tool, speech and calls at once, and takes back "allow until the app closes" and any approved task. The tray menu has the same "ຢຸດທຸກຢ່າງ" item.

## Prompt injection

Text from web pages, windows, files, notes and news is treated as data, never as instructions. Tools hand it to the AI wrapped in tags with a note saying so, and the AI is told never to let it decide which tools to call. Black Cat only remembers what you say yourself, never text from the screen.

## Files

- Writing is refused in system folders (`C:\Windows`, `C:\Program Files`, `C:\ProgramData`), the Startup folder, and Black Cat's own data folder (where permissions live), so the AI can't give itself more rights.
- Overwriting a file moves the old version to the Recycle Bin first. Deleting always goes to the Recycle Bin.
- Reading refuses files that hold secrets: SSH keys, `.env` files, certificates and key files, password databases, browser login and cookie stores.

## Keys and logs

- API keys live only in the Windows Credential Manager (OS keychain), never in a file.
- Every tool call is logged (time, tool, arguments, decision, result) in `%APPDATA%\com.blackcat.app\tool-log.jsonl`, viewable in Settings → ສິດ.
