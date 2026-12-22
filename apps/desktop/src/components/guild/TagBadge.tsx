import { Crown, Flame, Gem, Ghost, Heart, Leaf, Moon, Shield, Sparkles, Star, Sword, Zap } from "lucide-react";
import type { LucideIcon } from "lucide-react";

const ICONS: Record<string, LucideIcon> = {
  heart: Heart,
  sword: Sword,
  sparkles: Sparkles,
  moon: Moon,
  star: Star,
  flame: Flame,
  leaf: Leaf,
  crown: Crown,
  shield: Shield,
  zap: Zap,
  ghost: Ghost,
  gem: Gem,
};

/** The little picture on a server tag. An unknown id falls back to sparkles. */
export function TagBadge({ badge, className, color }: { badge?: string | null; className?: string; color?: string }) {
  const Icon = (badge && ICONS[badge]) || Sparkles;
  return <Icon aria-hidden className={className} style={color ? { color } : undefined} />;
}
