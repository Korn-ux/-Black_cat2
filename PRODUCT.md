# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(Tauri 2 desktop app on Windows: React UI in WebView2 windows. A transparent always-on-top character window plus an ordinary framed settings window.)

## Users

The developer and their friends: Lao speakers on Windows with some technical comfort, trying the app and giving feedback. They open the settings window occasionally (first setup, then small tweaks), at any time of day.

## Product Purpose

Black Cat is a small animated companion who lives on the Windows desktop: she walks along the taskbar, sits on window edges, chats by text or voice, and can do things on the computer for the user. Success: a new friend sets her up alone, without editing files, and can talk to her and ask her to do things.

## Positioning

Lao-first, works offline on a local model (Ollama) with on-device speech models, and acts on the computer only through tools with permission levels: risky actions ask every time, dangerous ones are off until enabled, and there is an emergency stop.

## Operating Context

- Character window: 300×440 transparent, click-through except on her pixels.
- Settings window: 760×600 framed, hidden on close (lives in the tray), sections Brain, Voice, Character, Permissions, General, plus a 3-step first-run onboarding.
- Providers: Anthropic, OpenAI-compatible (OpenAI, Ollama, LM Studio, OpenRouter, NVIDIA). Speech: sherpa-onnx models downloaded on first use; optional ElevenLabs.

## Capabilities and Constraints

- UI copy is Lao now; Lao + English via i18n is planned (docs/PLAN.md).
- API keys live only in the OS keychain; settings in tauri-plugin-store `settings.json`.
- Font: Noto Sans Lao / Phetsarath OT fallback, system UI for Latin.
- Offline Lao speech output is not available yet; Lao voice will come from a cloud TTS.

## Brand Commitments

- Name: Black Cat. Wake word (planned): "Black Cat".
- Original character art by the developer: flat vector, black / white / green jacket (public/sprites). App icon and cursors are the developer's own drawings (round sunglasses, hand cursors).
- The settings window should look black-and-white film noir (user request, binding).

## Evidence on Hand

Character poses (public/sprites, 13 poses), app icon (src-tauri/icons/app-icon-source.png), cursors (public/cursors). No testimonials, users, or metrics exist; none may be invented.

## Product Principles

1. Lao first; never make the user feel the app was built for someone else.
2. Safe by default: the user always sees and controls what she does on their computer.
3. Works without the internet whenever the task allows.
4. Setup without files: everything a friend needs is in the UI.
