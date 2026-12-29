import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { SettingsPanel } from "../chat/SettingsPanel";
import { VoicePanel } from "../chat/VoicePanel";
import { ToolsPanel } from "../tools/ToolsPanel";
import { CharacterPanel } from "./CharacterPanel";
import { GeneralPanel } from "./GeneralPanel";
import { UsagePanel } from "./UsagePanel";
import { SkillsPanel } from "./SkillsPanel";
import { TeamPanel } from "./TeamPanel";
import { AuditPanel } from "./AuditPanel";
import { NewsPanel } from "./NewsPanel";
import { MemoryPanel } from "./MemoryPanel";
import { Onboarding } from "./Onboarding";
import { appSettings, type Section } from "./api";
import { Icon, type IconName } from "./noir";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "@fontsource/noto-sans-lao/700.css";
import "@fontsource/ibm-plex-sans-condensed/500.css";
import "@fontsource/ibm-plex-sans-condensed/600.css";
import "../App.css";
import "./settings.css";

const NAV: { id: Exclude<Section, "onboarding">; label: string; icon: IconName }[] = [
  { id: "brain", label: "ສະໝອງ", icon: "brain" },
  { id: "voice", label: "ສຽງ", icon: "mic" },
  { id: "character", label: "ຕົວລະຄອນ", icon: "person" },
  { id: "memory", label: "ຄວາມຈຳ", icon: "memory" },
  { id: "tools", label: "ສິດ", icon: "shield" },
  { id: "team", label: "ທີມ AI", icon: "person" },
  { id: "audit", label: "Audit", icon: "gauge" },
  { id: "skills", label: "Skills", icon: "book" },
  { id: "news", label: "ຂ່າວ", icon: "news" },
  { id: "usage", label: "ການໃຊ້ງານ", icon: "gauge" },
  { id: "general", label: "ທົ່ວໄປ", icon: "sliders" },
];

/** The second window: settings by section, or the first-run walkthrough. */
export function SettingsApp() {
  const [section, setSection] = useState<Section | null>(null);
  const [savedNote, setSavedNote] = useState(false);

  useEffect(() => {
    document.documentElement.classList.add("settings-window");
    appSettings.general().then((g) => setSection((s) => s ?? (g.onboarded ? "brain" : "onboarding")));
    const off = listen<Section>("settings-section", (e) => setSection(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (!section) return null;

  if (section === "onboarding") {
    return (
      <main className="settings-page onboarding-page">
        <Onboarding onDone={() => setSection("brain")} />
      </main>
    );
  }

  return (
    <main className="settings-page">
      <nav className="side" aria-label="ໝວດການຕັ້ງຄ່າ">
        <div className="brand">
          <img src="/sprites/shades.png" alt="" aria-hidden />
          <span>Black Cat</span>
        </div>
        <ul className="nav">
          {NAV.map((n) => (
            <li key={n.id}>
              <button
                type="button"
                className={section === n.id ? "nav-item active" : "nav-item"}
                aria-current={section === n.id ? "page" : undefined}
                onClick={() => setSection(n.id)}
              >
                <Icon name={n.icon} size={17} />
                <span>{n.label}</span>
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <div className="content">
        {section === "brain" && (
          <SettingsPanel
            onSaved={() => {
              setSavedNote(true);
              window.setTimeout(() => setSavedNote(false), 2000);
            }}
          />
        )}
        {section === "voice" && <VoicePanel />}
        {section === "character" && <CharacterPanel />}
        {section === "tools" && <ToolsPanel />}
        {section === "team" && <TeamPanel />}
        {section === "audit" && <AuditPanel />}
        {section === "usage" && <UsagePanel />}
        {section === "skills" && <SkillsPanel />}
        {section === "news" && <NewsPanel />}
        {section === "memory" && <MemoryPanel />}
        {section === "general" && <GeneralPanel onRestartOnboarding={() => setSection("onboarding")} />}
        {savedNote && (
          <div className="toast" role="status">
            ບັນທຶກແລ້ວ ✓
          </div>
        )}
      </div>
    </main>
  );
}
