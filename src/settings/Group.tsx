import type { ReactNode } from "react";
import "./groups.css";

/**
 * Settings pages are made of titled groups of rows (see DESIGN.md, "Groups").
 * A group: a small heading, an optional note, and a framed panel of rows.
 */
export function Group({ title, note, children, danger }: { title: string; note?: ReactNode; children: ReactNode; danger?: boolean }) {
  return (
    <section className={danger ? "n-group danger" : "n-group"} aria-label={title}>
      <h3>{title}</h3>
      {note && <p className="n-note">{note}</p>}
      <div className="n-panel">{children}</div>
    </section>
  );
}

/**
 * One setting: label (and hint) on the left, its control on the right.
 * `stack` puts a wide control (URL, key, model) under the label instead.
 * A row is a <label> so the text focuses the control; `div` when it holds
 * several controls (buttons) that a label must not wrap.
 */
export function Row({
  label,
  hint,
  children,
  stack,
  div,
  wide,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children?: ReactNode;
  stack?: boolean;
  div?: boolean;
  /** Control column wider than the default (long option names). */
  wide?: boolean;
}) {
  const cls = ["n-row", stack && "stack", wide && "wide"].filter(Boolean).join(" ");
  const inner = (
    <>
      <span className="n-row-text">
        <span className="n-label">{label}</span>
        {hint && <span className="n-hint">{hint}</span>}
      </span>
      {children && <span className="n-ctl">{children}</span>}
    </>
  );
  return div ? <div className={cls}>{inner}</div> : <label className={cls}>{inner}</label>;
}

/** Rarely changed settings, folded at the end of a group. */
export function More({ children, open, label = "ຂັ້ນສູງ" }: { children: ReactNode; open?: boolean; label?: string }) {
  return (
    <details className="n-more" open={open || undefined}>
      <summary>{label}</summary>
      {children}
    </details>
  );
}
