import { check, type Update } from "@tauri-apps/plugin-updater";

/** A newer signed version, or null (none, offline, or no release yet). */
export async function findUpdate(): Promise<Update | null> {
  try {
    return await check();
  } catch {
    return null;
  }
}

/** Download and install; on Windows the app closes for the installer. */
export async function installUpdate(update: Update, onProgress: (percent: number | null) => void): Promise<void> {
  let total = 0;
  let done = 0;
  await update.downloadAndInstall((e) => {
    if (e.event === "Started") total = e.data.contentLength ?? 0;
    if (e.event === "Progress") {
      done += e.data.chunkLength;
      onProgress(total ? Math.round((done / total) * 100) : null);
    }
  });
}
