/** Pixel art badges on a 12×12 grid: [shape, highlights, shade]. */
const ART: Record<string, [string, string, string]> = {
  heart: [
    "M2 1h3v1h-3zM7 1h3v1h-3zM1 2h10v1h-10zM1 3h10v1h-10zM1 4h10v1h-10zM1 5h10v1h-10zM2 6h8v1h-8zM3 7h6v1h-6zM4 8h4v1h-4zM5 9h2v1h-2z",
    "M2 2h2v1h-2zM2 3h1v1h-1z",
    "M10 3h1v1h-1zM10 4h1v1h-1zM10 5h1v1h-1zM9 6h1v1h-1zM8 7h1v1h-1zM7 8h1v1h-1zM6 9h1v1h-1z",
  ],
  sword: [
    "M9 0h3v1h-3zM8 1h4v1h-4zM7 2h4v1h-4zM6 3h4v1h-4zM5 4h4v1h-4zM1 5h1v1h-1zM4 5h4v1h-4zM1 6h6v1h-6zM2 7h4v1h-4zM2 8h4v1h-4zM1 9h3v1h-3zM5 9h2v1h-2zM0 10h3v1h-3zM0 11h2v1h-2z",
    "M9 0h2v1h-2zM8 1h2v1h-2zM7 2h2v1h-2zM6 3h2v1h-2zM5 4h2v1h-2zM4 5h2v1h-2zM3 6h2v1h-2z",
    "M11 1h1v1h-1zM10 2h1v1h-1zM9 3h1v1h-1zM8 4h1v1h-1zM7 5h1v1h-1zM6 6h1v1h-1zM5 7h1v1h-1zM2 8h1v1h-1zM3 9h1v1h-1zM2 10h1v1h-1zM0 11h2v1h-2z",
  ],
  sparkles: [
    "M5 0h1v1h-1zM5 1h1v1h-1zM4 2h3v1h-3zM2 3h7v1h-7zM0 4h11v1h-11zM2 5h7v1h-7zM4 6h3v1h-3zM10 6h1v1h-1zM5 7h1v1h-1zM9 7h3v1h-3zM5 8h1v1h-1zM10 8h1v1h-1zM1 9h1v1h-1zM0 10h3v1h-3zM1 11h1v1h-1z",
    "M5 1h1v1h-1zM5 2h1v1h-1zM4 3h3v1h-3zM2 4h7v1h-7zM4 5h3v1h-3zM5 6h1v1h-1zM5 7h1v1h-1zM10 7h1v1h-1zM1 10h1v1h-1z",
    "",
  ],
  moon: [
    "M4 0h3v1h-3zM2 1h4v1h-4zM1 2h4v1h-4zM1 3h3v1h-3zM0 4h4v1h-4zM0 5h4v1h-4zM0 6h5v1h-5zM0 7h6v1h-6zM10 7h2v1h-2zM1 8h10v1h-10zM1 9h10v1h-10zM2 10h8v1h-8zM4 11h4v1h-4z",
    "M4 1h1v1h-1zM2 2h2v1h-2zM2 3h1v1h-1zM1 4h1v1h-1zM1 5h1v1h-1z",
    "M11 7h1v1h-1zM10 8h1v1h-1zM1 9h1v1h-1zM10 9h1v1h-1zM2 10h2v1h-2zM8 10h2v1h-2zM4 11h4v1h-4z",
  ],
  star: [
    "M5 0h2v1h-2zM5 1h2v1h-2zM4 2h4v1h-4zM4 3h4v1h-4zM0 4h12v1h-12zM1 5h10v1h-10zM2 6h8v1h-8zM3 7h6v1h-6zM2 8h8v1h-8zM2 9h4v1h-4zM7 9h3v1h-3zM1 10h3v1h-3zM9 10h2v1h-2zM1 11h1v1h-1zM10 11h1v1h-1z",
    "M5 0h1v1h-1zM5 1h1v1h-1zM4 2h2v1h-2zM4 3h1v1h-1zM0 4h4v1h-4zM1 5h1v1h-1z",
    "M10 5h1v1h-1zM9 6h1v1h-1zM8 7h1v1h-1zM9 8h1v1h-1zM5 9h1v1h-1zM9 9h1v1h-1zM3 10h1v1h-1zM10 10h1v1h-1zM1 11h1v1h-1zM10 11h1v1h-1z",
  ],
  flame: [
    "M5 0h1v1h-1zM5 1h2v1h-2zM4 2h3v1h-3zM4 3h4v1h-4zM10 3h1v1h-1zM2 4h1v1h-1zM4 4h5v1h-5zM10 4h1v1h-1zM1 5h10v1h-10zM1 6h10v1h-10zM0 7h12v1h-12zM0 8h12v1h-12zM0 9h12v1h-12zM1 10h10v1h-10zM2 11h8v1h-8z",
    "M5 6h1v1h-1zM4 7h3v1h-3zM3 8h5v1h-5zM3 9h5v1h-5zM4 10h3v1h-3z",
    "M11 7h1v1h-1zM11 8h1v1h-1zM10 9h2v1h-2zM9 10h2v1h-2zM2 11h2v1h-2zM7 11h3v1h-3z",
  ],
  leaf: [
    "M6 1h6v1h-6zM4 2h8v1h-8zM3 3h9v1h-9zM2 4h10v1h-10zM2 5h10v1h-10zM1 6h11v1h-11zM1 7h10v1h-10zM1 8h10v1h-10zM2 9h8v1h-8zM2 10h6v1h-6zM1 11h1v1h-1z",
    "M6 2h2v1h-2zM10 2h1v1h-1zM4 3h2v1h-2zM9 3h1v1h-1zM3 4h1v1h-1zM8 4h1v1h-1zM7 5h1v1h-1zM6 6h1v1h-1zM5 7h1v1h-1zM4 8h1v1h-1zM3 9h1v1h-1zM2 10h1v1h-1z",
    "M11 5h1v1h-1zM11 6h1v1h-1zM10 7h1v1h-1zM9 8h2v1h-2zM8 9h2v1h-2zM3 10h5v1h-5zM1 11h1v1h-1z",
  ],
  crown: [
    "M5 1h2v1h-2zM5 2h2v1h-2zM0 3h2v1h-2zM4 3h4v1h-4zM10 3h2v1h-2zM0 4h2v1h-2zM4 4h4v1h-4zM10 4h2v1h-2zM1 5h2v1h-2zM4 5h4v1h-4zM9 5h2v1h-2zM1 6h10v1h-10zM1 7h10v1h-10zM1 8h10v1h-10zM1 9h10v1h-10zM1 10h10v1h-10z",
    "M5 1h1v1h-1zM0 3h1v1h-1zM4 3h1v1h-1zM10 3h1v1h-1zM4 4h1v1h-1zM1 6h1v1h-1zM1 7h1v1h-1zM4 7h1v1h-1zM7 7h1v1h-1zM1 10h1v1h-1z",
    "M6 2h1v1h-1zM7 3h1v1h-1zM1 4h1v1h-1zM7 4h1v1h-1zM11 4h1v1h-1zM10 5h1v1h-1zM10 6h1v1h-1zM10 7h1v1h-1zM10 8h1v1h-1zM1 9h10v1h-10zM10 10h1v1h-1z",
  ],
  shield: [
    "M0 0h12v1h-12zM0 1h12v1h-12zM0 2h12v1h-12zM0 3h12v1h-12zM0 4h12v1h-12zM0 5h12v1h-12zM0 6h12v1h-12zM1 7h10v1h-10zM1 8h10v1h-10zM2 9h8v1h-8zM3 10h6v1h-6zM5 11h2v1h-2z",
    "M1 1h5v1h-5zM1 2h1v1h-1zM1 3h1v1h-1zM1 4h1v1h-1zM1 5h1v1h-1z",
    "M11 1h1v1h-1zM7 2h3v1h-3zM11 2h1v1h-1zM7 3h3v1h-3zM11 3h1v1h-1zM7 4h3v1h-3zM11 4h1v1h-1zM7 5h3v1h-3zM11 5h1v1h-1zM2 6h4v1h-4zM11 6h1v1h-1zM2 7h4v1h-4zM10 7h1v1h-1zM2 8h4v1h-4zM10 8h1v1h-1zM3 9h3v1h-3zM9 9h1v1h-1zM5 10h1v1h-1zM7 10h2v1h-2zM5 11h2v1h-2z",
  ],
  zap: [
    "M6 0h4v1h-4zM5 1h4v1h-4zM4 2h4v1h-4zM3 3h5v1h-5zM2 4h9v1h-9zM1 5h10v1h-10zM5 6h5v1h-5zM4 7h4v1h-4zM4 8h3v1h-3zM3 9h3v1h-3zM3 10h2v1h-2zM2 11h2v1h-2z",
    "M6 0h2v1h-2zM5 1h2v1h-2zM4 2h2v1h-2zM3 3h2v1h-2zM2 4h2v1h-2zM1 5h1v1h-1zM5 6h1v1h-1zM4 7h1v1h-1zM4 8h1v1h-1zM3 9h1v1h-1z",
    "M8 1h1v1h-1zM7 2h1v1h-1zM7 3h1v1h-1zM10 5h1v1h-1zM9 6h1v1h-1zM7 7h1v1h-1zM6 8h1v1h-1zM5 9h1v1h-1zM4 10h1v1h-1zM3 11h1v1h-1z",
  ],
  ghost: [
    "M4 0h4v1h-4zM2 1h8v1h-8zM1 2h10v1h-10zM1 3h10v1h-10zM0 4h12v1h-12zM0 5h12v1h-12zM0 6h12v1h-12zM0 7h12v1h-12zM0 8h12v1h-12zM0 9h12v1h-12zM0 10h12v1h-12zM0 11h1v1h-1zM4 11h2v1h-2zM7 11h2v1h-2zM11 11h1v1h-1z",
    "M4 1h2v1h-2zM2 2h2v1h-2zM2 3h1v1h-1z",
    "M10 3h1v1h-1zM2 4h2v1h-2zM8 4h2v1h-2zM11 4h1v1h-1zM2 5h2v1h-2zM8 5h2v1h-2zM11 5h1v1h-1zM11 6h1v1h-1zM11 7h1v1h-1zM11 8h1v1h-1zM11 9h1v1h-1zM2 10h1v1h-1zM9 10h1v1h-1zM11 10h1v1h-1zM11 11h1v1h-1z",
  ],
  gem: [
    "M3 1h6v1h-6zM2 2h8v1h-8zM1 3h10v1h-10zM0 4h12v1h-12zM0 5h12v1h-12zM1 6h10v1h-10zM2 7h8v1h-8zM3 8h6v1h-6zM4 9h4v1h-4zM5 10h2v1h-2z",
    "M2 2h3v1h-3zM1 3h3v1h-3zM1 5h5v1h-5zM1 6h4v1h-4zM2 7h3v1h-3zM3 8h2v1h-2zM4 9h1v1h-1z",
    "M10 3h1v1h-1zM10 4h2v1h-2zM0 5h1v1h-1zM10 5h2v1h-2zM8 6h3v1h-3zM8 7h2v1h-2zM7 8h2v1h-2zM6 9h2v1h-2zM6 10h1v1h-1z",
  ],
};

/** The little picture on a server tag. An unknown id falls back to sparkles. */
export function TagBadge({ badge, className, color }: { badge?: string | null; className?: string; color?: string }) {
  const [shape, light, shade] = (badge && ART[badge]) || ART.sparkles;
  return (
    <svg aria-hidden viewBox="0 0 12 12" shapeRendering="crispEdges" className={className} style={color ? { color } : undefined}>
      <path d={shape} fill="currentColor" />
      <path d={light} fill="#fff" fillOpacity={0.55} />
      <path d={shade} fill="#000" fillOpacity={0.35} />
    </svg>
  );
}
