import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

/** Mirrors media::MediaInfo in Rust. */
export interface MediaInfo {
  title: string;
  artist: string;
  app: string;
  playing: boolean;
  can_prev: boolean;
  can_next: boolean;
  can_play_pause: boolean;
  can_seek: boolean;
  position: number;
  duration: number;
  cover: string | null;
}

export type MediaAction = "play_pause" | "next" | "previous";

export const media = {
  get: () => invoke<MediaInfo | null>("media_get").catch(() => null),
  control: (action: MediaAction) => invoke<void>("media_control", { action }),
  seek: (seconds: number) => invoke<void>("media_seek", { seconds }),
};

/** What's playing right now, kept up to date from the Rust poll. */
export function useNowPlaying() {
  const [info, setInfo] = useState<MediaInfo | null>(null);
  const [at, setAt] = useState(() => performance.now());

  useEffect(() => {
    media.get().then((i) => {
      setInfo(i);
      setAt(performance.now());
    });
    const off = listen<MediaInfo | null>("media-changed", (e) => {
      setInfo(e.payload);
      setAt(performance.now());
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  return { info, receivedAt: at };
}

export function formatTime(s: number): string {
  if (!Number.isFinite(s) || s <= 0) return "0:00";
  const m = Math.floor(s / 60);
  const sec = Math.floor(s % 60);
  return `${m}:${String(sec).padStart(2, "0")}`;
}
