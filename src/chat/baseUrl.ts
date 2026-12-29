/** Checks the Base URL typed in Settings → Brain, so a wrong address is
 *  explained before "Test" fails with a vague error. */

export interface UrlProblem {
  /** Plain Lao explanation. */
  text: string;
  /** A URL that would work, offered as a one-click fix. */
  fix?: string;
}

const host = (u: string) => u.replace(/^https?:\/\//i, "").split(/[/:?#]/)[0].toLowerCase();
const tidy = (u: string) => u.trim().replace(/\/+$/, "").toLowerCase();

/**
 * `presetUrl` is the provider's own address ("" for "other").
 * Returns null when the URL looks fine.
 */
export function baseUrlProblem(url: string, presetUrl: string, label: string): UrlProblem | null {
  const u = url.trim();
  const fixOrPreset = presetUrl || undefined;
  if (!u) return { text: presetUrl ? "ຍັງບໍ່ມີ Base URL." : "ໃສ່ Base URL ຂອງ server ທີ່ຈະໃຊ້ (ເບິ່ງໃນເອກະສານຂອງ server ນັ້ນ).", fix: fixOrPreset };
  if (/\s/.test(u)) return { text: "ມີຍະຫວ່າງ (space) ຢູ່ໃນ URL.", fix: u.replace(/\s+/g, "") };
  if (!/^https?:\/\//i.test(u)) return { text: "ຕ້ອງຂຶ້ນຕົ້ນດ້ວຍ https:// (ຫຼື http:// ສຳລັບ server ໃນເຄື່ອງ).", fix: `https://${u}` };

  const endpoint = u.match(/\/(chat\/completions|completions|messages|models)\/?$/i);
  if (endpoint) {
    return { text: `ບໍ່ຕ້ອງໃສ່ /${endpoint[1]} ທ້າຍ: ແອັບຕື່ມໃຫ້ເອງ.`, fix: u.slice(0, endpoint.index) };
  }
  if (presetUrl && host(u) !== host(presetUrl)) {
    return { text: `URL ນີ້ບໍ່ແມ່ນຂອງ ${label}: key ແລະ model ຈະໃຊ້ບໍ່ໄດ້.`, fix: presetUrl };
  }
  if (presetUrl && tidy(u) !== tidy(presetUrl)) {
    return { text: `ຕ່າງຈາກທີ່ຢູ່ມາດຕະຖານຂອງ ${label}.`, fix: presetUrl };
  }
  if (!presetUrl && !/\/v\d+[a-z]*(\/openai)?\/?$/i.test(u)) {
    return { text: "server ແບບ OpenAI ສ່ວນຫຼາຍລົງທ້າຍດ້ວຍ /v1. ກວດໃນເອກະສານຂອງ server ອີກເທື່ອ." };
  }
  return null;
}
