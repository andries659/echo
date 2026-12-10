import clsx from "clsx";
import { Eye, EyeOff } from "lucide-react";
import { type InputHTMLAttributes, type ReactNode, useId, useState } from "react";

interface FieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "id"> {
  label: string;
  error?: string | null;
  hint?: ReactNode;
  /** Adds a show/hide toggle for password inputs. */
  reveal?: boolean;
}

/** Labelled text input with an inline error tied to it for screen readers. */
export function Field({ label, error, hint, reveal, type, className, ...rest }: FieldProps) {
  const id = useId();
  const [shown, setShown] = useState(false);
  const inputType = reveal ? (shown ? "text" : "password") : type;
  return (
    <div className={className}>
      <label htmlFor={id} className="text-[0.8125rem] font-semibold text-muted">
        {label}
      </label>
      <div className="relative mt-1.5">
        <input
          id={id}
          type={inputType}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-err` : hint ? `${id}-hint` : undefined}
          spellCheck={false}
          className={clsx(
            "selectable h-10 w-full rounded-lg bg-rail px-3 text-[0.9375rem] ring-1 outline-none focus:ring-2 disabled:opacity-60",
            error ? "ring-dnd focus:ring-dnd" : "ring-line focus:ring-accent",
            reveal && "pr-10",
          )}
          {...rest}
        />
        {reveal && (
          <button
            type="button"
            onClick={() => setShown((v) => !v)}
            aria-label={shown ? "Hide password" : "Show password"}
            className="absolute inset-y-0 right-0 grid w-10 place-items-center text-faint hover:text-fg"
          >
            {shown ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
          </button>
        )}
      </div>
      {error ? (
        <p id={`${id}-err`} role="alert" className="mt-1.5 text-[0.8125rem] text-dnd">
          {error}
        </p>
      ) : hint ? (
        <p id={`${id}-hint`} className="mt-1.5 text-[0.8125rem] text-faint">
          {hint}
        </p>
      ) : null}
    </div>
  );
}

type Tone = "primary" | "ghost" | "danger" | "danger-outline";

export function Button({
  tone = "primary",
  busy,
  children,
  className,
  disabled,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { tone?: Tone; busy?: boolean }) {
  return (
    <button
      disabled={disabled || busy}
      aria-busy={busy || undefined}
      className={clsx(
        "inline-flex h-10 items-center justify-center gap-2 rounded-lg px-4 text-sm font-semibold transition-colors disabled:opacity-50",
        tone === "primary" && "bg-accent text-on-accent hover:brightness-105",
        tone === "ghost" && "text-fg ring-1 ring-line hover:bg-hover",
        tone === "danger" && "bg-dnd text-white hover:brightness-110",
        tone === "danger-outline" && "text-dnd ring-1 ring-dnd/40 hover:bg-dnd/10",
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
}

/** Form-level message for errors that don't belong to one field. */
export function FormError({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <p role="alert" className="selectable rounded-lg bg-dnd/12 px-3 py-2.5 text-sm leading-relaxed text-dnd ring-1 ring-dnd/30">
      {message}
    </p>
  );
}
