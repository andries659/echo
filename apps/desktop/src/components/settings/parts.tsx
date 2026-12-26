import clsx from "clsx";
import type { ReactNode } from "react";

/** A titled run of setting rows, with a rule between one group and the next. */
export function Group({ title, desc, children }: { title?: string; desc?: string; children: ReactNode }) {
  return (
    <section className="mt-8 border-t border-line pt-8 first-of-type:mt-0 first-of-type:border-t-0 first-of-type:pt-0">
      {title && <h3 className="font-display text-xl font-semibold tracking-tight">{title}</h3>}
      {desc && <p className="mt-0.5 text-sm text-muted">{desc}</p>}
      <div className={clsx("flex flex-col gap-2", title && "mt-4")}>{children}</div>
    </section>
  );
}

/** Label on the left, value and action on the right; anything more goes underneath. */
export function Row({ label, desc, value, action, children }: { label: string; desc?: string; value?: ReactNode; action?: ReactNode; children?: ReactNode }) {
  return (
    <div>
      <div className="flex min-h-12 items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-[0.9375rem] font-semibold">{label}</p>
          {desc && <p className="text-sm text-muted">{desc}</p>}
        </div>
        {value && <div className="min-w-0 truncate text-sm text-muted">{value}</div>}
        {action && <div className="shrink-0">{action}</div>}
      </div>
      {children && <div className="mt-2 mb-3">{children}</div>}
    </div>
  );
}

export function Switch({ label, on, disabled, onChange }: { label: string; on: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!on)}
      className={clsx("relative block h-6 w-11 rounded-full transition-colors disabled:opacity-60", on ? "bg-accent" : "bg-hover ring-1 ring-line")}
    >
      <span className={clsx("absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform", on && "translate-x-5")} />
    </button>
  );
}
