/** The ECHO mark: a source point and two echoes. Inherits `currentColor`. */
export function EchoMark({ className = "" }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden="true">
      <g fill="none" stroke="currentColor" strokeLinecap="round">
        <path d="M24.1 18.8 A13.2 13.2 0 0 1 24.1 45.2" strokeWidth="4.2" />
        <path d="M24.1 12.3 A19.7 19.7 0 0 1 24.1 51.7" strokeWidth="3.6" opacity="0.55" />
      </g>
      <circle cx="24.1" cy="32" r="5.8" fill="currentColor" />
    </svg>
  );
}
