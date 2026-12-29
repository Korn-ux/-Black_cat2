/** Files given to her in the chat: pictures and documents (📎 or dropped). */

/** Mirrors brain::attach::AttachInfo. */
export interface AttachInfo {
  path: string;
  name: string;
  kind: "image" | "video" | "folder" | "doc";
  error: "secret" | "missing" | "folder" | "big" | "binary" | "unreadable" | null;
  detail: string | null;
}

/** A document or folder waiting to be sent: documents send text, folders send a filtered tree. */
export interface AttachedDoc {
  path: string;
  name: string;
  isFolder?: boolean;
}

export const MAX_PICS = 12;
export const MAX_DOCS = 20;

/** Why a file can't be attached, in plain Lao. */
export function attachError(info: AttachInfo): string {
  const n = info.name || info.path;
  switch (info.error) {
    case "secret":
      return `ບໍ່ເປີດ ${n}: ໄຟລ໌ນີ້ອາດມີລະຫັດ ຫຼື ກະແຈລັບ`;
    case "missing":
      return `ບໍ່ພົບໄຟລ໌ ${n}`;
    case "folder":
      return `${n} ເປັນໂຟນເດີ: ເລືອກໄຟລ໌ໃນນັ້ນແທນ`;
    case "big":
      return `${n} ໃຫຍ່ເກີນໄປ`;
    case "binary":
      return `${n} ອ່ານບໍ່ໄດ້: ຮັບແຕ່ຮູບ, ວິດີໂອ, ໄຟລ໌ຂໍ້ຄວາມ, PDF, Word, Excel ແລະ PowerPoint`;
    case "unreadable":
      return info.detail?.includes("no text")
        ? `${n} ບໍ່ມີຂໍ້ຄວາມໃຫ້ອ່ານ (ອາດເປັນຮູບສະແກນ)`
        : `ເປີດ ${n} ບໍ່ໄດ້: ໄຟລ໌ອາດເສຍ ຫຼື ມີລະຫັດລັອກ`;
    default:
      return "";
  }
}

/** Add new documents, skipping ones already attached, up to MAX_DOCS. */
export function addDocs(have: AttachedDoc[], more: AttachedDoc[]): { docs: AttachedDoc[]; dropped: number } {
  const docs = [...have];
  let dropped = 0;
  for (const d of more) {
    if (docs.some((x) => x.path.toLowerCase() === d.path.toLowerCase())) continue;
    if (docs.length >= MAX_DOCS) dropped++;
    else docs.push(d);
  }
  return { docs, dropped };
}

/** The file type shown on a document chip (PDF, DOCX…). */
export function docBadge(name: string): string {
  const ext = name.includes(".") ? name.split(".").pop()!.toUpperCase() : "";
  return ext.length > 0 && ext.length <= 4 ? ext : "FILE";
}

/** Bytes from the backend as a Blob, so a picture file is shrunk like a pasted one. */
export function base64Blob(base64: string, type: string): Blob {
  const bin = atob(base64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new Blob([bytes], { type });
}

/** Words to send when only files/folders were given (the model needs a message). */
export function defaultText(pics: number, docs: number, videos = 0, folders = 0): string {
  if (videos && (docs || pics)) return "ເບິ່ງວິດີໂອ ແລະ ໄຟລ໌ທີ່ແນບມານີ້ແດ່";
  if (videos) return videos > 1 ? "ເບິ່ງ ແລະ ວິເຄາະວິດີໂອເຫຼົ່ານີ້ແດ່" : "ເບິ່ງ ແລະ ວິເຄາະວິດີໂອນີ້ແດ່";
  if (folders && folders === docs && !pics) return folders > 1 ? "ເບິ່ງໂຄງສ້າງໂຟນເດີເຫຼົ່ານີ້ແດ່" : "ເບິ່ງໂຄງສ້າງໂຟນເດີນີ້ແດ່";
  if (docs && pics) return "ເບິ່ງຮູບ ແລະ ໄຟລ໌ນີ້ແດ່";
  if (docs) return docs > 1 ? "ອ່ານໄຟລ໌ເຫຼົ່ານີ້ແດ່" : "ອ່ານໄຟລ໌ນີ້ແດ່";
  return "ເບິ່ງຮູບນີ້ແດ່";
}

/** Words, a picture, a video or a file alone can be sent (submit adds words for the model). */
export function canSend(typed: string, pics: number, docs: number, videos = 0): boolean {
  return typed.trim().length > 0 || pics > 0 || docs > 0 || videos > 0;
}
