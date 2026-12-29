import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "@fontsource/noto-sans-lao/700.css";
import { docs, folderOf, isSvg, safeLink, svgsIn, svgSrc, type DocView } from "./docs";
import "./doc.css";

/** Put an SVG on the clipboard: pasted into Figma (Ctrl+V) it becomes editable layers. */
function copyForFigma(svg: string): Promise<void> {
  return navigator.clipboard.writeText(svg);
}

/** The text inside a code block (hast nodes from react-markdown). */
type HastNode = { type: string; value?: string; tagName?: string; properties?: { className?: unknown }; children?: HastNode[] };
function textOf(node: HastNode | undefined): string {
  if (!node) return "";
  if (node.type === "text") return node.value ?? "";
  return (node.children ?? []).map(textOf).join("");
}

/** Markdown is data: links open in the browser, pictures from the web never load;
 *  a ```svg block shows as the drawing, with a button to copy it for Figma. */
function markdownParts(onCopied: (message: string) => void): Components {
  return {
    ...MD,
    pre: ({ node, children }) => {
      const code = (node?.children?.[0] as HastNode | undefined) ?? undefined;
      const cls = code?.properties?.className;
      const svg = Array.isArray(cls) && cls.includes("language-svg") ? textOf(code).trim() : "";
      if (!isSvg(svg)) return <pre>{children}</pre>;
      return (
        <figure className="doc-figure">
          <img className="doc-svg" src={svgSrc(svg)} alt="SVG" />
          <figcaption>
            <button
              type="button"
              className="secondary"
              onClick={() =>
                copyForFigma(svg).then(
                  () => onCopied("ກັອບປີ້ແລ້ວ ✓ ເປີດ Figma ແລ້ວກົດ Ctrl+V: ຈະໄດ້ເປັນ layer ທີ່ແກ້ໄດ້"),
                  (e) => onCopied(String(e)),
                )
              }
            >
              ກັອບປີ້ໄປ Figma
            </button>
          </figcaption>
        </figure>
      );
    },
  };
}

const MD: Components = {
  a: ({ href, children }) => {
    const url = safeLink(href);
    return (
      <a
        href={url ?? undefined}
        onClick={(e) => {
          e.preventDefault();
          if (url) openUrl(url).catch(() => {});
        }}
        title={url ?? undefined}
      >
        {children}
      </a>
    );
  },
  img: ({ alt }) => <span className="doc-img-alt">[ຮູບ: {alt || "ບໍ່ມີຊື່"}]</span>,
};

/**
 * The document window: shows the note or file she just wrote, with buttons
 * to open it in its own app, show it in File Explorer, or copy it.
 */
export function DocApp() {
  const [doc, setDoc] = useState<DocView | null>(null);
  const [recent, setRecent] = useState<[string, string][]>([]);
  const [status, setStatus] = useState<string | null>(null);

  async function load(path?: string) {
    try {
      setDoc(await docs.get(path));
      setRecent(await docs.recent());
      setStatus(null);
    } catch (err) {
      setStatus(String(err));
    }
  }

  useEffect(() => {
    document.documentElement.classList.add("doc-window");
    load();
    const off = listen<string>("doc-open", ({ payload }) => load(payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function act(f: () => Promise<void>, done?: string) {
    try {
      await f();
      if (done) setStatus(done);
    } catch (err) {
      setStatus(String(err));
    }
  }

  if (!doc) {
    return (
      <main className="doc-empty">
        <p>ຍັງບໍ່ມີເອກະສານ</p>
        <p className="muted">ເມື່ອ Black Cat ຂຽນບັນທຶກ ຫຼື ໄຟລ໌ໃຫ້, ມັນຈະສະແດງຢູ່ນີ້.</p>
        {status && <p className="muted">{status}</p>}
      </main>
    );
  }

  const drawings = svgsIn(doc);
  return (
    <main className="doc">
      <header className="doc-head">
        <div className="doc-title">
          <h1 title={doc.name}>{doc.name}</h1>
          <span className="muted" title={doc.path}>
            {folderOf(doc.path)}
          </span>
        </div>
        <div className="doc-actions">
          {recent.length > 1 && (
            <select value={doc.path} onChange={(e) => load(e.target.value)} aria-label="ເອກະສານອື່ນທີ່ຂຽນມື້ນີ້">
              {recent.map(([path, name]) => (
                <option key={path} value={path}>
                  {name}
                </option>
              ))}
            </select>
          )}
          {drawings.length > 0 && (
            <button
              type="button"
              className="secondary"
              title="ກັອບປີ້ຮູບແຕ້ມ (SVG) ແລ້ວກົດ Ctrl+V ໃນ Figma"
              onClick={() => act(() => copyForFigma(drawings[0]), "ກັອບປີ້ແລ້ວ ✓ ເປີດ Figma ແລ້ວກົດ Ctrl+V: ຈະໄດ້ເປັນ layer ທີ່ແກ້ໄດ້")}
            >
              ກັອບປີ້ໄປ Figma{drawings.length > 1 ? " (ຮູບທີ 1)" : ""}
            </button>
          )}
          <button type="button" className="secondary" onClick={() => act(() => navigator.clipboard.writeText(doc.content), "ສຳເນົາແລ້ວ ✓")}>
            ສຳເນົາ
          </button>
          <button type="button" className="secondary" onClick={() => act(() => docs.reveal(doc.path))}>
            ເປີດໂຟນເດີ
          </button>
          <button type="button" className="primary" onClick={() => act(() => docs.openExternal(doc.path))}>
            ເປີດໃນແອັບ
          </button>
        </div>
      </header>
      {status && (
        <div className="doc-status" role="status">
          {status}
        </div>
      )}
      <article className={`doc-body ${doc.kind}`}>
        {doc.kind === "markdown" ? (
          <ReactMarkdown remarkPlugins={[remarkGfm]} components={markdownParts(setStatus)}>
            {doc.content}
          </ReactMarkdown>
        ) : doc.kind === "svg" ? (
          <img className="doc-svg" src={svgSrc(doc.content)} alt={doc.name} />
        ) : (
          <pre>{doc.content}</pre>
        )}
      </article>
    </main>
  );
}
