import clsx from "clsx";
import type { LucideIcon } from "lucide-react";
import type { ButtonHTMLAttributes } from "react";
import { Tooltip } from "./Tooltip";

interface Props extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> {
  icon: LucideIcon;
  label: string;
  /** Shown instead of `label` when the action is not available yet. */
  unavailableReason?: string;
  active?: boolean;
  tooltipSide?: "top" | "right" | "bottom";
  size?: "sm" | "md";
}

/**
 * Square icon button. When `unavailableReason` is set the button is
 * disabled and its tooltip says why. ECHO never ships a button that
 * silently does nothing.
 */
export function IconButton({
  icon: Icon,
  label,
  unavailableReason,
  active,
  tooltipSide = "top",
  size = "md",
  className,
  ...rest
}: Props) {
  const disabled = Boolean(unavailableReason) || rest.disabled;
  const { onClick, disabled: _ignored, ...buttonProps } = rest;
  return (
    <Tooltip label={unavailableReason ?? label} side={tooltipSide}>
      {/* aria-disabled (not `disabled`) keeps it focusable and hoverable so the reason is readable. */}
      <button
        type="button"
        aria-label={label}
        aria-pressed={active}
        {...buttonProps}
        aria-disabled={disabled || undefined}
        onClick={disabled ? undefined : onClick}
        className={clsx(
          "grid place-items-center rounded-md transition-colors",
          size === "sm" ? "size-7" : "size-8",
          disabled
            ? "cursor-not-allowed text-faint opacity-60"
            : active
              ? "bg-accent-soft text-accent"
              : "text-muted hover:bg-hover hover:text-fg",
          className,
        )}
      >
        <Icon className={size === "sm" ? "size-4" : "size-[1.125rem]"} strokeWidth={2} />
      </button>
    </Tooltip>
  );
}
