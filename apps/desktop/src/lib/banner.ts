import { roleColor } from "./permissions";

/** The CSS gradient for a community banner's two colours, if it has any. */
export function bannerGradient(color?: number | null, color2?: number | null): string | undefined {
  const a = color ? roleColor(color) : undefined;
  if (!a) return undefined;
  const b = color2 ? roleColor(color2) : a;
  return `linear-gradient(135deg, ${a}, ${b})`;
}
