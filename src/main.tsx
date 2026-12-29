import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { isSettingsWindow } from "./settings/api";
import { SettingsApp } from "./settings/SettingsApp";
import { PlayerApp } from "./media/PlayerApp";

// Only the document window needs the Markdown renderer: load it there alone.
const DocApp = React.lazy(() => import("./docs/DocApp").then((m) => ({ default: m.DocApp })));

const which = new URLSearchParams(window.location.search).get("window");
const isPlayerWindow = which === "player";

// One bundle, four windows: the character (main), settings, the music player and documents.
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isSettingsWindow ? (
      <SettingsApp />
    ) : isPlayerWindow ? (
      <PlayerApp />
    ) : which === "doc" ? (
      <React.Suspense fallback={null}>
        <DocApp />
      </React.Suspense>
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
