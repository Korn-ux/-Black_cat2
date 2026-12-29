/** Line icons for the settings window. */

type IconName = "brain" | "mic" | "person" | "shield" | "sliders" | "check" | "gauge" | "book" | "news" | "memory" | "speaker" | "download" | "warn" | "refresh";

const PATHS: Record<IconName, React.ReactNode> = {
  brain: (
    <>
      <path d="M9 4a3 3 0 0 0-3 3v.5a3 3 0 0 0-2 2.8 3 3 0 0 0 1 4.7A3 3 0 0 0 9 20a2 2 0 0 0 3-1V5a2 2 0 0 0-3-1Z" />
      <path d="M15 4a3 3 0 0 1 3 3v.5a3 3 0 0 1 2 2.8 3 3 0 0 1-1 4.7A3 3 0 0 1 15 20a2 2 0 0 1-3-1" />
      <path d="M8 11h2M14 13h2" />
    </>
  ),
  mic: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21M9 21h6" />
    </>
  ),
  person: (
    <>
      <circle cx="12" cy="7.5" r="3.5" />
      <path d="M5 21c.8-4 3.6-6 7-6s6.2 2 7 6" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3l7 3v5c0 4.5-3 8.2-7 10-4-1.8-7-5.5-7-10V6z" />
      <path d="M9 12l2 2 4-4" />
    </>
  ),
  sliders: (
    <>
      <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="10" cy="17" r="2" />
    </>
  ),
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  speaker: (
    <>
      <path d="M4 9.5h3l4.5-4v13l-4.5-4H4z" />
      <path d="M15 9a4 4 0 0 1 0 6M17.5 6.5a7.5 7.5 0 0 1 0 11" />
    </>
  ),
  download: <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14" />,
  warn: (
    <>
      <path d="M12 4l9 15.5H3z" />
      <path d="M12 10v4.5M12 17h.01" />
    </>
  ),
  refresh: <path d="M19 12a7 7 0 1 1-2.05-4.95M19 4.5V8h-3.5" />,
  gauge: (
    <>
      <path d="M4.5 17a8 8 0 1 1 15 0" />
      <path d="M12 13l3.5-4" />
      <circle cx="12" cy="13" r="1.2" />
    </>
  ),
  memory: (
    <>
      <rect x="4" y="4.5" width="16" height="4.5" rx="1" />
      <path d="M5.5 9v9.5A1.5 1.5 0 0 0 7 20h10a1.5 1.5 0 0 0 1.5-1.5V9M10 13h4" />
    </>
  ),
  news: (
    <>
      <path d="M5 5h11v13.5A1.5 1.5 0 0 0 17.5 20H6.5A1.5 1.5 0 0 1 5 18.5z" />
      <path d="M16 9h3v9.5a1.5 1.5 0 0 1-3 0M8 8.5h5M8 12h5M8 15.5h3" />
    </>
  ),
  book: (
    <>
      <path d="M5 4.5h9.5A2.5 2.5 0 0 1 17 7v12.5H7.5A2.5 2.5 0 0 1 5 17z" />
      <path d="M5 17a2.5 2.5 0 0 1 2.5-2.5H17M9 8.5h5" />
    </>
  ),
};

export function Icon({ name, size = 20 }: { name: IconName; size?: number }) {
  return (
    <svg
      className="n-icon"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      {PATHS[name]}
    </svg>
  );
}

export type { IconName };
