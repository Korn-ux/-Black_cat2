import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Pose } from "./ai/brain";
import { Character } from "./character/Character";
import { useCompanion } from "./character/useCompanion";
import { EXIT_MS } from "./character/states";
import { ChatPanel, type VoiceInput } from "./chat/ChatPanel";
import { useClickThrough } from "./desktop/useClickThrough";
import { useCallState, useVoice, voice, voiceErrorText } from "./voice/voice";
import { CallBar } from "./voice/CallBar";
import { useToolActivity } from "./tools/tools";
import { ApprovalCard } from "./tools/ApprovalCard";
import { ControlBar } from "./tools/ControlBar";
import { UpdateCard } from "./settings/UpdateCard";
import { appSettings, type Appearance } from "./settings/api";
import { useNowPlaying } from "./media/media";
import { tellSeated } from "./media/player";
import { ContextMenu, type MenuAction } from "./character/ContextMenu";
import { invoke } from "@tauri-apps/api/core";
import { tools } from "./tools/tools";
import "./App.css";
import "./chat/ground.css";

type Panel = "none" | "chat";

/** Loudness above which the mouth is drawn open. */
const MOUTH_OPEN_LEVEL = 0.15;
/** If a spoken reply never starts playing (e.g. voice can't read it), stop waiting. */
const SPEECH_START_TIMEOUT = 2500;

function App() {
  const [look, setLook] = useState<Appearance | null>(null);
  // What's playing (YouTube, Spotify…): a small player card above her.
  const { info: track } = useNowPlaying();
  const quietMode = look?.quiet ?? false;
  const { state, ledgeKind, facing, force, setFrozen, isGrabbed, setWide, handlers } = useCompanion(
    look?.character.speed ?? 1,
    look?.character.scale ?? 1,
    // While music plays she sits and listens (not in quiet mode: she stays put).
    !!track?.playing && !quietMode,
  );
  const [panel, setPanel] = useState<Panel>("none");
  const quiet = look?.quiet ?? false;

  // Chat open: a bigger window, room for long replies and the side panes.
  // Before paint: the page hides while the window resizes (grow.ts resizeHidden),
  // so the chat never shows squeezed into the small window first.
  useLayoutEffect(() => setWide(panel === "chat"), [panel, setWide]);

  // Size, speed, sunglasses and quiet mode come from the settings window.
  useEffect(() => {
    appSettings.appearance().then(setLook);
    const off = listen<Appearance>("appearance-changed", (e) => setLook(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);
  const [voiceInput, setVoiceInput] = useState<VoiceInput | null>(null);
  const [voiceNotice, setVoiceNotice] = useState<VoiceInput | null>(null);
  /** Pose to take once she stops speaking; undefined = nothing waiting. */
  const afterSpeech = useRef<Pose | null | undefined>(undefined);

  useClickThrough(isGrabbed);

  const wasPlaying = useRef(false);
  const activity = useToolActivity();

  // A question needs an answer: make sure she's visible. No setFocus: the
  // app the user works in should keep keyboard focus for typing tools.
  useEffect(() => {
    if (activity.asks.length > 0) getCurrentWindow().show();
  }, [activity.asks.length]);

  /** Open a panel (she holds still while it's open) or close it. */
  const show = useCallback(
    (next: Panel) => {
      setPanel(next);
      setFrozen(next !== "none" || quiet);
      if (next !== "none") getCurrentWindow().setFocus();
    },
    [setFrozen, quiet],
  );

  // Quiet mode: she sits down and stays put.
  useEffect(() => {
    setFrozen(quiet || panel !== "none");
    if (quiet) force("sit");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [quiet]);

  const settle = useCallback((pose: Pose | null) => force(pose ?? "idle"), [force]);

  const v = useVoice({
    onTranscript: (text) => {
      setPanel((p) => (p === "chat" ? p : "chat"));
      setFrozen(true);
      setVoiceInput((prev) => ({ text, n: (prev?.n ?? 0) + 1 }));
    },
    onError: (e) => {
      show("chat");
      setVoiceNotice((prev) => ({ text: voiceErrorText(e), n: (prev?.n ?? 0) + 1 }));
      if (e.kind === "asr_missing") window.setTimeout(() => appSettings.open("voice"), 1800);
    },
    onUnsupported: () => {},
  });

  // Holding the talk key opens the chat bubble to show that she's listening.
  useEffect(() => {
    if (v.phase === "listening" && panel === "none") show("chat");
  }, [v.phase, panel, show]);

  // Talking pose follows the actual audio, not just the text stream.
  const speaking = useRef(false);
  useEffect(() => {
    speaking.current = v.speaking;
    if (v.speaking) {
      force("talk");
    } else if (afterSpeech.current !== undefined) {
      settle(afterSpeech.current);
      afterSpeech.current = undefined;
    }
  }, [v.speaking, force, settle]);

  const onReplyDone = useCallback(
    (pose: Pose | null, spoken: boolean) => {
      if (!spoken) {
        settle(pose);
        return;
      }
      afterSpeech.current = pose;
      window.setTimeout(() => {
        if (!speaking.current && afterSpeech.current !== undefined) {
          settle(afterSpeech.current);
          afterSpeech.current = undefined;
        }
      }, SPEECH_START_TIMEOUT);
    },
    [settle],
  );

  // Music starts: she sits down to listen. Music stops: she gets up.
  useEffect(() => {
    const playing = !!track?.playing;
    // (On the player she already sits listening, legs over the edge.)
    if (playing && !wasPlaying.current && panel === "none" && !quiet && ledgeKind !== "player") force("music");
    if (!playing && wasPlaying.current && state === "music") force("idle");
    wasPlaying.current = playing;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [track?.playing]);

  /** She walks into her door, then `done` runs (hide the window or quit). */
  const leave = useCallback(
    (done: () => void) => {
      const played = force("exit");
      window.setTimeout(done, played ? EXIT_MS : 0);
    },
    [force],
  );

  // Hide/show/quit from the tray: into the door, and back out.
  useEffect(() => {
    const offs = [
      listen("char-exit", () => leave(() => getCurrentWindow().hide())),
      listen("char-quit", () => leave(() => invoke("quit_app"))),
      listen("char-enter", () => {
        force("enter");
      }),
    ];
    return () => {
      offs.forEach((p) => p.then((f) => f()));
    };
  }, [force, leave]);

  useEffect(() => {
    const off = listen<string>("tray-action", ({ payload }) => {
      switch (payload) {
        case "chat":
          show("chat");
          break;
        case "dance":
        case "music":
        case "sleep":
          force(payload);
          break;
        case "wake":
          force("idle");
          break;
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, [force, show]);

  // Hands-free call.
  const call = useCallState();
  const inCall = call !== "off";
  const toggleCall = useCallback(() => {
    if (inCall) {
      voice.callStop();
    } else {
      show("chat"); // her replies show in the bubble too
      voice.callStart().catch(() => {});
    }
  }, [inCall, show]);

  // Right-click menu.
  const [menuAt, setMenuAt] = useState<{ x: number; y: number } | null>(null);
  // Between sending a message and the first words of the reply.
  const [thinking, setThinking] = useState(false);
  const openMenu = useCallback((x: number, y: number) => {
    setMenuAt({ x, y });
    // Focused, so a click anywhere else (losing focus) closes it.
    getCurrentWindow().setFocus();
  }, []);
  const onMenuAction = (a: MenuAction) => {
    switch (a) {
      case "chat":
        show("chat");
        break;
      case "settings":
        appSettings.open();
        break;
      case "call":
        toggleCall();
        break;
      case "quiet":
        appSettings.setQuiet(!quiet);
        break;
      case "dance":
      case "music":
      case "sleep":
        force(a);
        break;
      case "wake":
        force("idle");
        break;
      case "stop":
        tools.stop();
        break;
      case "hide":
        leave(() => getCurrentWindow().hide());
        break;
      case "quit":
        leave(() => invoke("quit_app"));
        break;
    }
  };

  // The music player is its own window; tell it when she sits on it.
  const onPlayer = ledgeKind === "player";
  useEffect(() => tellSeated(onPlayer), [onPlayer]);

  return (
    <main className="stage">
      {activity.asks[0] && panel !== "chat" && <ApprovalCard key={activity.asks[0].id} ask={activity.asks[0]} />}
      {activity.controlling && <ControlBar />}
      {!activity.asks[0] && <UpdateCard />}
      {call !== "off" && <CallBar state={call} />}
      {panel === "chat" && (
        <ChatPanel
          onTalk={() => {
            setThinking(false);
            force("talk");
          }}
          onReplyDone={(pose, spoken) => {
            setThinking(false);
            onReplyDone(pose, spoken);
          }}
          onOpenSettings={() => appSettings.open("brain")}
          onClose={() => show("none")}
          voiceInput={voiceInput}
          voiceNotice={voiceNotice}
          phase={v.phase}
          steps={activity.steps}
          controlling={activity.controlling}
          onSendStart={() => {
            activity.clearSteps();
            setThinking(true);
          }}
        />
      )}
      <div className={panel === "chat" ? "ground open" : "ground"}>
        {/* Steps and files now live in the reply bubble; the left column
            stays so she keeps the middle. */}
        {panel === "chat" && <div className="pane-slot pane-slot-left" />}
      <Character
        state={state}
        facing={facing}
        chip={look?.character.sunglasses ?? false}
        scale={look?.character.scale ?? 1}
        mouthOpen={state === "talk" && v.level > MOUTH_OPEN_LEVEL}
        listening={v.phase === "listening" || call === "hearing"}
        thinking={thinking}
        looking={activity.looking}
        handlers={handlers}
        chatOpen={panel === "chat"}
        onChat={() => show(panel === "none" ? "chat" : "none")}
        onSettings={() => appSettings.open("brain")}
        notes={state === "dance" || state === "music" || (onPlayer && state === "perch" && !!track?.playing)}
        onMenu={openMenu}
        inCall={inCall}
        onCall={toggleCall}
      />
        {panel === "chat" && (
          <div className="pane-slot pane-slot-right">
            {activity.asks[0] && <ApprovalCard key={activity.asks[0].id} ask={activity.asks[0]} docked />}
          </div>
        )}
      </div>
      {menuAt && <ContextMenu at={menuAt} quiet={quiet} inCall={inCall} onAction={onMenuAction} onClose={() => setMenuAt(null)} />}
    </main>
  );
}

export default App;
