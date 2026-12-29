import { docBadge, type AttachedDoc } from "./attach";
import { Glyph } from "./glyphs";
import type { Attached } from "./images";
import { quoteLine } from "./turns";
import { formatTimestamp, type AttachedVideo } from "./video";

interface Props {
  /** The earlier message the next one replies to. */
  replyTo: { user: string } | null;
  onUnreply: () => void;
  pics: Attached[];
  onRemovePic: (id: number) => void;
  docs: AttachedDoc[];
  onRemoveDoc: (path: string) => void;
  videos: AttachedVideo[];
  onRemoveVideo: (id: number) => void;
  /** Files are being dragged over the window. */
  dragging: boolean;
}

/** What goes with the next message, above the input box: the message it
 *  replies to, pictures, videos, files, and where to drop more. */
export function Outgoing({
  replyTo,
  onUnreply,
  pics,
  onRemovePic,
  docs,
  onRemoveDoc,
  videos,
  onRemoveVideo,
  dragging,
}: Props) {
  return (
    <>
      {replyTo && (
        <div className="chat-replying" title={replyTo.user}>
          <Glyph name="reply" size={13} />
          <span className="chat-replying-text">
            ຕອບກັບ: <span>{quoteLine(replyTo.user)}</span>
          </span>
          <button type="button" onClick={onUnreply} aria-label="ບໍ່ຕອບກັບ" title="ບໍ່ຕອບກັບ">
            <Glyph name="close" size={12} />
          </button>
        </div>
      )}
      {pics.length > 0 && (
        <ul className="chat-pics" aria-label="ຮູບທີ່ຈະສົ່ງ">
          {pics.map((p) => (
            <li key={p.id}>
              <img src={p.url} alt="" />
              <button type="button" onClick={() => onRemovePic(p.id)} aria-label="ເອົາຮູບອອກ">
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {videos.length > 0 && (
        <ul className="chat-videos" aria-label="ວິດີໂອທີ່ຈະສົ່ງ">
          {videos.map((v) => (
            <li key={v.id} title={v.path ?? v.name}>
              {v.thumbUrl && <img className="chat-video-thumb" src={v.thumbUrl} alt="" />}
              <span className="chat-video-meta">
                <span className="chat-video-name">{v.name}</span>
                <span className="chat-video-sub">
                  {v.duration > 0 ? `${formatTimestamp(v.duration)} · ` : ""}
                  {v.frames.length} ເຟຣມ
                </span>
              </span>
              <button type="button" onClick={() => onRemoveVideo(v.id)} aria-label={`ເອົາ ${v.name} ອອກ`}>
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {docs.length > 0 && (
        <ul className="chat-docs" aria-label="ໄຟລ໌ ແລະ ໂຟນເດີທີ່ຈະສົ່ງ">
          {docs.map((d) => (
            <li key={d.path} title={d.path}>
              {d.isFolder ? (
                <span className="chat-doc-badge folder" aria-hidden>
                  <Glyph name="folder" size={12} />
                </span>
              ) : (
                <span className="chat-doc-badge">{docBadge(d.name)}</span>
              )}
              <span className="chat-doc-name">{d.name}</span>
              <button type="button" onClick={() => onRemoveDoc(d.path)} aria-label={`ເອົາ ${d.name} ອອກ`}>
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {dragging && <div className="chat-drop">ປ່ອຍໄຟລ໌, ໂຟນເດີ, ຮູບ ຫຼື ວິດີໂອໃສ່ນີ້ ເພື່ອສົ່ງໃຫ້ Black Cat</div>}
    </>
  );
}
