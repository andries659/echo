import { Clock } from "lucide-react";

/** A settings page for something not built yet: says what and when, no fake controls. */
export function PlannedSection({ title, phase, items }: { title: string; phase: string; items: string[] }) {
  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">{title}</h2>
      <div className="mt-6 rounded-xl border border-dashed border-line p-5">
        <p className="flex items-center gap-2 text-sm font-semibold text-muted">
          <Clock className="size-4 text-accent" />
          Arrives in {phase}
        </p>
        <ul className="mt-3 flex list-disc flex-col gap-1.5 pl-9 text-[0.9375rem] text-muted marker:text-faint">
          {items.map((i) => (
            <li key={i}>{i}</li>
          ))}
        </ul>
      </div>
    </div>
  );
}
