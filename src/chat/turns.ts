import type { ChatLine, SavedStep, SavedWork } from "../ai/brain";

/** One message the user sent and what she answered. */
export interface Turn {
  key: number;
  /** The saved user message (0 = not saved: queued, failed, or still being answered). */
  id: number;
  user: string;
  /** Her answer (or the error), empty until it arrives. */
  reply: string;
  /** queued: waiting for her to finish the one before. */
  status: "queued" | "answering" | "done" | "failed";
  /** Pictures sent with it. */
  pics: number;
  /** Paths of the files attached to it. */
  files: string[];
  /** The start of the earlier message it replies to ("" = none). */
  quote: string;
  /** Tool steps she took for it, and the files she made. */
  steps: SavedStep[];
  works: SavedWork[];
  /** How long the answer took (0 = not known). */
  secs: number;
}

/** A new message, waiting its turn. */
export function newTurn(key: number, user: string, pics = 0, files: string[] = [], quote = ""): Turn {
  return { key, id: 0, user, reply: "", status: "queued", pics, files, quote, steps: [], works: [], secs: 0 };
}

/** The file name at the end of a path. */
export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

/** History saves "(sent N picture(s))" under a message that had pictures, */
const PICS_NOTE = /\s*\(sent (\d+) picture\(s\)\)\s*$/;
/** before that "(attached file(s): path; path)" when files were attached, */
const FILES_NOTE = /\s*\(attached file\(s\): ([^\n]*)\)\s*$/;
/** and before that "(replying to: «start of the earlier message»)" (reply_to.rs). */
const QUOTE_NOTE = /\s*\(replying to: «([^\n]*)»\)\s*$/;

/** A saved user message: the words, how many pictures, which files, what it replies to. */
export function splitUserLine(text: string): { user: string; pics: number; files: string[]; quote: string } {
  let user = text;
  const cut = (re: RegExp) => {
    const m = re.exec(user);
    if (m) user = user.slice(0, m.index);
    return m?.[1];
  };
  const pics = Number(cut(PICS_NOTE) ?? 0);
  const files = (cut(FILES_NOTE) ?? "").split("; ").filter(Boolean);
  const quote = cut(QUOTE_NOTE) ?? "";
  return { user, pics, files, quote };
}

/** The one-line start of a message, as history keeps it (like reply_to.rs). */
export function quoteLine(user: string): string {
  const one = user.split(/\s+/).filter(Boolean).join(" ");
  const chars = [...one];
  return chars.length <= 80 ? one : chars.slice(0, 80).join("").trimEnd() + "…";
}

/** A saved chat's messages as turns: each user message with the replies after it. */
export function turnsFrom(lines: ChatLine[], firstKey = 1): Turn[] {
  const turns: Turn[] = [];
  for (const line of lines) {
    if (line.role === "user") {
      const { user, pics, files, quote } = splitUserLine(line.text);
      const t = newTurn(firstKey + turns.length, user, pics, files, quote);
      turns.push({ ...t, id: line.id, status: "done" });
    } else if (turns.length) {
      const t = turns[turns.length - 1];
      t.reply = [t.reply, line.text].filter(Boolean).join("\n");
      if (line.extra) {
        t.steps = [...t.steps, ...line.extra.steps];
        t.works = [...t.works, ...line.extra.works];
        t.secs += line.extra.secs;
      }
    }
    // A reply with no message before it (never saved that way) is skipped.
  }
  return turns;
}

/** Change one turn. */
export function patchTurn(turns: Turn[], key: number, patch: Partial<Turn>): Turn[] {
  return turns.map((t) => (t.key === key ? { ...t, ...patch } : t));
}

/** The next message waiting to be sent, if she is free. */
export function nextQueued(turns: Turn[]): Turn | undefined {
  return turns.find((t) => t.status === "queued");
}

/** After a stop: the waiting messages leave the list and go back to the
 *  input box (after anything already typed), so nothing typed is lost. */
export function takeQueued(turns: Turn[], typed: string): { turns: Turn[]; input: string } {
  const waiting = turns.filter((t) => t.status === "queued");
  if (!waiting.length) return { turns, input: typed };
  const input = [typed.trim(), ...waiting.map((t) => t.user)].filter(Boolean).join("\n\n");
  return { turns: turns.filter((t) => t.status !== "queued"), input };
}

/** When a chat was last used: the time today, otherwise day/month (and year if not this one). */
export function chatWhen(unixSecs: number, now = new Date()): string {
  const d = new Date(unixSecs * 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  if (d.toDateString() === now.toDateString()) return `${two(d.getHours())}:${two(d.getMinutes())}`;
  const day = `${d.getDate()}/${d.getMonth() + 1}`;
  return d.getFullYear() === now.getFullYear() ? day : `${day}/${d.getFullYear()}`;
}
