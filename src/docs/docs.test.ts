import { describe, expect, it } from "vitest";
import { badgeOf, folderOf, isSvg, safeLink, svgsIn, svgSrc } from "./docs";

describe("document window helpers", () => {
  it("only lets web and mail links out", () => {
    expect(safeLink("https://example.com/a")).toBe("https://example.com/a");
    expect(safeLink("mailto:a@b.c")).toBe("mailto:a@b.c");
    expect(safeLink("javascript:alert(1)")).toBeNull();
    expect(safeLink("file:///C:/Windows/win.ini")).toBeNull();
    expect(safeLink("relative/page")).toBeNull();
    expect(safeLink(undefined)).toBeNull();
  });

  it("shows SVG as an encoded image", () => {
    const src = svgSrc('<svg xmlns="http://www.w3.org/2000/svg"><script>x</script></svg>');
    expect(src.startsWith("data:image/svg+xml;charset=utf-8,")).toBe(true);
    expect(src).not.toContain("<");
  });

  it("splits the folder from a Windows path", () => {
    expect(folderOf(String.raw`C:\Users\a\Documents\Black Cat\ບັນທຶກ\note.md`)).toBe(String.raw`C:\Users\a\Documents\Black Cat\ບັນທຶກ`);
    expect(folderOf("C:/notes/a.md")).toBe("C:/notes");
    expect(folderOf("note.md")).toBe("");
  });
});

describe("badgeOf", () => {
  it("labels a work by its extension", () => {
    expect(badgeOf("ແຜນ.md")).toBe("MD");
    expect(badgeOf("logo.svg")).toBe("SVG");
    expect(badgeOf("noext")).toBe("FILE");
    expect(badgeOf(".hidden")).toBe("FILE");
    expect(badgeOf("a.markdown")).toBe("FILE");
  });
});

describe("SVG for Figma", () => {
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><g id="Layer-Start"><rect width="4" height="4"/></g></svg>';

  it("finds the drawings in a note or an SVG file", () => {
    const note = `# Flowchart\n\nທຳອິດ:\n\n\`\`\`svg\n${svg}\n\`\`\`\n\nແລ້ວ:\n\n\`\`\`svg\n${svg}\n\`\`\``;
    expect(svgsIn({ kind: "markdown", content: note })).toEqual([svg, svg]);
    expect(svgsIn({ kind: "svg", content: `\n${svg}\n` })).toEqual([svg]);
    expect(svgsIn({ kind: "markdown", content: `ຮູບ: ${svg} ແລ້ວ` })).toEqual([svg]);
    expect(svgsIn({ kind: "markdown", content: "```js\nconst a = 1;\n```" })).toEqual([]);
    expect(svgsIn({ kind: "text", content: svg })).toEqual([]);
  });

  it("knows a whole drawing from a fragment", () => {
    expect(isSvg(svg)).toBe(true);
    expect(isSvg(`<?xml version="1.0"?>\n${svg}`)).toBe(true);
    expect(isSvg("<g><rect/></g>")).toBe(false);
    expect(isSvg("<svg><g>")).toBe(false);
  });
});
