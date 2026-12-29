import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { brain } from "../ai/brain";
import { addDocs, attachError, base64Blob, MAX_PICS, type AttachedDoc } from "./attach";
import { loadImage, type Attached } from "./images";
import {
  extractVideoFramesFromBlob,
  MAX_VIDEOS,
  videoFromBackendFrames,
  videoMimeType,
  type AttachedVideo,
} from "./video";

/**
 * Pictures, videos and documents waiting to be sent with the next message:
 * pasted (Ctrl+V), picked with 📎, or dropped on the chat. `say` shows a notice.
 */
export function useAttachments(say: (text: string) => void) {
  const [pics, setPics] = useState<Attached[]>([]);
  const [docs, setDocs] = useState<AttachedDoc[]>([]);
  const [videos, setVideos] = useState<AttachedVideo[]>([]);
  /** Files are being dragged over the window. */
  const [dragging, setDragging] = useState(false);
  /** The latest attachments, for additions that finish after an await
   *  (synced on every render, and updated right away when adding). */
  const now = useRef({ pics, docs, videos });
  now.current = { pics, docs, videos };

  async function warnIfBlind(label: string) {
    if ((await brain.canSee().catch(() => true)) === false) {
      say(`model ນີ້ເບິ່ງ${label}ບໍ່ໄດ້ 🖼️ ປ່ຽນເປັນ model ທີ່ເຫັນຮູບ (ເຊັ່ນ gemma3, Claude, Gemini) ໃນການຕັ້ງຄ່າ`);
    }
  }

  async function addPictures(files: Iterable<Blob>) {
    const list = Array.from(files).filter((f) => f.type.startsWith("image/"));
    if (!list.length) return;
    let loaded: Attached[];
    try {
      loaded = await Promise.all(list.map(loadImage));
    } catch {
      return say("ເປີດຮູບນີ້ບໍ່ໄດ້");
    }
    // Counted against the pictures there are now (others may have come in meanwhile).
    const all = [...now.current.pics, ...loaded];
    now.current.pics = all.slice(0, MAX_PICS);
    setPics(now.current.pics);
    if (all.length > MAX_PICS) say(`ສົ່ງຮູບໄດ້ເທື່ອລະ ${MAX_PICS} ຮູບ`);
    await warnIfBlind("ຮູບ");
  }

  async function addVideoBlobs(files: Iterable<File>) {
    const list = Array.from(files).filter((f) => f.type.startsWith("video/"));
    if (!list.length) return;
    const loaded: AttachedVideo[] = [];
    const problems: string[] = [];
    for (const file of list) {
      if (now.current.videos.length + loaded.length >= MAX_VIDEOS) {
        problems.push(`ແນບວິດີໂອໄດ້ເທື່ອລະ ${MAX_VIDEOS} ໄຟລ໌`);
        break;
      }
      const name = file.name || "video.mp4";
      say(`🎬 ກຳລັງອ່ານວິດີໂອ ${name}…`);
      try {
        loaded.push(await extractVideoFramesFromBlob(file, name, undefined, 6));
      } catch {
        problems.push(`ເປີດວິດີໂອ ${name} ບໍ່ໄດ້: ຟໍແມັດນີ້ຍັງບໍ່ຮອງຮັບ`);
      }
    }
    if (loaded.length) {
      const all = [...now.current.videos, ...loaded].slice(0, MAX_VIDEOS);
      now.current.videos = all;
      setVideos(all);
      say(problems.length ? problems.join("\n") : `🎬 ພ້ອມວິເຄາະວິດີໂອແລ້ວ (${loaded.reduce((n, v) => n + v.frames.length, 0)} ເຟຣມ)`);
      await warnIfBlind("ຮູບ/ວິດີໂອ");
    } else if (problems.length) {
      say(problems.join("\n"));
    }
  }

  /** Files by path (picked or dropped): check each, then attach what can be used. */
  async function addPaths(paths: string[]) {
    if (!paths.length) return;
    let infos: Awaited<ReturnType<typeof brain.attachInfo>>;
    try {
      infos = await brain.attachInfo(paths);
    } catch (err) {
      return say(`ກວດໄຟລ໌ບໍ່ໄດ້: ${String(err)}`);
    }
    const problems = infos.filter((i) => i.error).map(attachError);
    const blobs: Blob[] = [];
    for (const i of infos.filter((x) => !x.error && x.kind === "image")) {
      try {
        const f = await brain.attachImage(i.path);
        blobs.push(base64Blob(f.base64, f.media_type));
      } catch {
        problems.push(`ເປີດຮູບ ${i.name} ບໍ່ໄດ້`);
      }
    }
    const fresh = infos
      .filter((x) => !x.error && (x.kind === "doc" || x.kind === "folder"))
      .map(({ path, name, kind }) => ({ path, name, isFolder: kind === "folder" }));
    if (fresh.length) {
      // Added to the files there are now, not the ones from before the checks.
      const r = addDocs(now.current.docs, fresh);
      now.current.docs = r.docs;
      setDocs(r.docs);
      if (r.dropped) problems.push(`ແນບໄຟລ໌/ໂຟນເດີໄດ້ເທື່ອລະ ${r.docs.length} ລາຍການ`);
    }
    const videoInfos = infos.filter((x) => !x.error && x.kind === "video");
    const addedVideos: AttachedVideo[] = [];
    for (const i of videoInfos) {
      const dup = [...now.current.videos, ...addedVideos].some(
        (v) => v.path && v.path.toLowerCase() === i.path.toLowerCase(),
      );
      if (dup) continue;
      if (now.current.videos.length + addedVideos.length >= MAX_VIDEOS) {
        problems.push(`ແນບວິດີໂອໄດ້ເທື່ອລະ ${MAX_VIDEOS} ໄຟລ໌`);
        break;
      }
      say(`🎬 ກຳລັງອ່ານວິດີໂອ ${i.name}…`);
      try {
        // Primary: native Windows Media Foundation (with ffmpeg fallback) in Rust.
        const native = await brain.attachVideoFrames(i.path, 6);
        addedVideos.push(videoFromBackendFrames(native, i.name, i.path));
      } catch (nativeErr) {
        // Fallback: WebView2 <video> + <canvas> (e.g. WebM VP9/AV1).
        try {
          const buf = await brain.attachVideo(i.path);
          const blob = new Blob([buf], { type: videoMimeType(i.name) });
          addedVideos.push(await extractVideoFramesFromBlob(blob, i.name, i.path, 6));
        } catch (webErr) {
          const detail = String(webErr || nativeErr).slice(0, 120);
          problems.push(`ເປີດວິດີໂອ ${i.name} ບໍ່ໄດ້ (${detail})`);
        }
      }
    }
    if (addedVideos.length) {
      const all = [...now.current.videos, ...addedVideos].slice(0, MAX_VIDEOS);
      now.current.videos = all;
      setVideos(all);
    }
    if (problems.length) {
      say(problems.join("\n"));
    } else if (addedVideos.length) {
      say(`🎬 ພ້ອມວິເຄາະວິດີໂອແລ້ວ (${addedVideos.reduce((n, v) => n + v.frames.length, 0)} ເຟຣມ)`);
    }
    if (blobs.length) await addPictures(blobs);
    if (addedVideos.length && !blobs.length) await warnIfBlind("ຮູບ/ວິດີໂອ");
  }

  async function pick() {
    try {
      await addPaths(await brain.attachPick());
    } catch (err) {
      say(String(err));
    }
  }

  async function pickFolder() {
    try {
      await addPaths(await brain.attachPickFolder());
    } catch (err) {
      say(String(err));
    }
  }

  // Files dropped on the window (Tauri hands over their paths).
  const latest = useRef(addPaths);
  latest.current = addPaths;
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter" || payload.type === "over") setDragging(true);
      else if (payload.type === "leave") setDragging(false);
      else {
        setDragging(false);
        latest.current(payload.paths);
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  function clear() {
    setPics([]);
    setDocs([]);
    setVideos([]);
  }

  return { pics, setPics, docs, setDocs, videos, setVideos, dragging, addPictures, addVideoBlobs, pick, pickFolder, clear };
}
