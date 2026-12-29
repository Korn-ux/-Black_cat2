import { describe, expect, it } from "vitest";
import { addDocs, attachError, base64Blob, canSend, defaultText, docBadge, MAX_DOCS, type AttachInfo } from "./attach";

const info = (patch: Partial<AttachInfo>): AttachInfo => ({ path: "C:\\a\\x.pdf", name: "x.pdf", kind: "doc", error: null, detail: null, ...patch });

describe("attachError", () => {
  it("explains each refusal in Lao, with the file name", () => {
    expect(attachError(info({ error: "secret", name: ".env" }))).toContain(".env");
    expect(attachError(info({ error: "binary" }))).toContain("PowerPoint");
    expect(attachError(info({ error: "unreadable", detail: "this PDF has no text to read (it is probably scanned pictures)" }))).toContain("ສະແກນ");
    expect(attachError(info({ error: "unreadable", detail: "could not read this PDF (bad xref)" }))).toContain("ເສຍ");
    expect(attachError(info({}))).toBe("");
  });
});

describe("addDocs", () => {
  it("skips files already attached (any letter case) and stops at the limit", () => {
    const have = [{ path: "C:\\A\\one.pdf", name: "one.pdf" }];
    const more = Array.from({ length: MAX_DOCS + 1 }, (_, i) => ({ path: `C:\\a\\${i}.md`, name: `${i}.md` }));
    const r = addDocs(have, [{ path: "c:\\a\\ONE.pdf", name: "ONE.pdf" }, ...more]);
    expect(r.docs).toHaveLength(MAX_DOCS);
    expect(r.docs[0].name).toBe("one.pdf");
    expect(r.dropped).toBe(2);
  });
});

describe("helpers", () => {
  it("badges, default words and bytes", async () => {
    expect(docBadge("ລາຄາລົດ.xlsx")).toBe("XLSX");
    expect(docBadge("README")).toBe("FILE");
    expect(defaultText(0, 1)).toBe("ອ່ານໄຟລ໌ນີ້ແດ່");
    expect(defaultText(1, 0)).toBe("ເບິ່ງຮູບນີ້ແດ່");
    expect(defaultText(2, 3)).toContain("ໄຟລ໌");
    expect(defaultText(0, 0, 1)).toContain("ວິດີໂອ");
    expect(defaultText(0, 1, 1)).toContain("ວິດີໂອ");
    expect(defaultText(0, 1, 0, 1)).toContain("ໂຟນເດີ");
    const b = base64Blob("aGk=", "image/png");
    expect(b.type).toBe("image/png");
    expect(new Uint8Array(await b.arrayBuffer())).toEqual(new Uint8Array([104, 105]));
  });
});

describe("canSend", () => {
  it("sends words, a picture or a file alone (found by agent-test)", () => {
    expect(canSend("", 0, 0)).toBe(false);
    expect(canSend("   ", 0, 0)).toBe(false);
    expect(canSend("ສະບາຍດີ", 0, 0)).toBe(true);
    expect(canSend("", 1, 0)).toBe(true);
    expect(canSend("", 0, 1)).toBe(true);
    expect(canSend("", 0, 0, 1)).toBe(true);
  });
});
