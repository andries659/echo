import clsx from "clsx";
import { AlertTriangle, Check, Moon, Sun } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";
import type { Background, Prefs } from "../../lib/types";
import { ACCENT_PRESETS, BACKGROUND_PRESETS, backgroundContrast, backgroundCss, usePrefs } from "../../stores/prefs";

/** Preview on every change, save once input settles (sliders, colour pickers). */
function useSettledUpdate(delay = 350) {
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  return (patch: Partial<Prefs>) => {
    usePrefs.getState().preview(patch);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => usePrefs.getState().update(patch), delay);
  };
}

export function AppearanceSettings() {
  const prefs = usePrefs((s) => s.prefs)!;
  const update = usePrefs((s) => s.update);
  const settle = useSettledUpdate();
  const isCustomAccent = !ACCENT_PRESETS.some((p) => p.value === prefs.accent);

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Appearance</h2>
      <p className="mt-1 text-sm text-muted">Saved on this device only.</p>

      <Row title="Theme">
        <div className="grid grid-cols-2 gap-3">
          {(["dark", "light"] as const).map((t) => (
            <button
              key={t}
              type="button"
              onClick={() => update({ theme: t })}
              aria-pressed={prefs.theme === t}
              className={clsx(
                "flex items-center gap-3 rounded-xl p-3 text-left ring-2 transition-colors",
                prefs.theme === t ? "ring-accent" : "ring-line hover:ring-faint",
              )}
            >
              <span
                className={clsx(
                  "grid size-10 place-items-center rounded-lg",
                  t === "dark" ? "bg-[#1c1926] text-[#ece8f4]" : "bg-[#f6f6f9] text-[#1d1a27] ring-1 ring-[#d0d0dc]",
                )}
              >
                {t === "dark" ? <Moon className="size-5" /> : <Sun className="size-5" />}
              </span>
              <span className="text-[0.9375rem] font-medium">{t === "dark" ? "Dark" : "Light"}</span>
            </button>
          ))}
        </div>
      </Row>

      <Row title="Accent colour">
        <div className="flex flex-wrap items-center gap-2.5">
          {ACCENT_PRESETS.map((p) => (
            <button
              key={p.value}
              type="button"
              title={p.name}
              aria-label={p.name}
              aria-pressed={prefs.accent === p.value}
              onClick={() => update({ accent: p.value })}
              className="grid size-9 place-items-center rounded-full ring-offset-2 ring-offset-main transition-transform hover:scale-105"
              style={{
                background: p.value,
                boxShadow: prefs.accent === p.value ? `0 0 0 2px var(--bg-main), 0 0 0 4px ${p.value}` : undefined,
              }}
            >
              {prefs.accent === p.value && <Check className="size-4 text-on-accent" strokeWidth={3} />}
            </button>
          ))}
          <label
            className={clsx(
              "flex h-9 cursor-pointer items-center gap-2 rounded-full px-3 text-sm font-medium ring-1",
              isCustomAccent ? "ring-accent text-fg" : "ring-line text-muted hover:text-fg",
            )}
          >
            <input
              type="color"
              value={prefs.accent}
              onChange={(e) => settle({ accent: e.target.value })}
              className="size-5 cursor-pointer rounded-full border-0 bg-transparent p-0"
              aria-label="Custom accent colour"
            />
            Custom
          </label>
        </div>
      </Row>

      <BackgroundRow />

      <Row title="Message density" hint="Compact fits more messages on screen.">
        <Segmented
          value={prefs.density}
          options={[
            { value: "cozy", label: "Cozy" },
            { value: "compact", label: "Compact" },
          ]}
          onChange={(v) => update({ density: v })}
        />
      </Row>

      <Row title="Text size" hint={`${prefs.font_scale}%`}>
        <input
          type="range"
          min={80}
          max={150}
          step={5}
          value={prefs.font_scale}
          onChange={(e) => settle({ font_scale: Number(e.target.value) })}
          className="w-full accent-[var(--accent)]"
          aria-label="Text size"
        />
        <div className="mt-1 flex justify-between text-xs text-faint">
          <span>80%</span>
          <span>150%</span>
        </div>
      </Row>

      <Row title="Reduce motion" hint="Turns off animations and transitions.">
        <Switch checked={prefs.reduce_motion} onChange={(v) => update({ reduce_motion: v })} label="Reduce motion" />
      </Row>
    </div>
  );
}

/** Solid colour or gradient behind conversations, with a live preview. */
function BackgroundRow() {
  const prefs = usePrefs((s) => s.prefs)!;
  const update = usePrefs((s) => s.update);
  const settle = useSettledUpdate();
  const bg = prefs.background;
  const set = (patch: Partial<Background>, now = false) => (now ? update : settle)({ background: { ...bg, ...patch } });
  const presets = BACKGROUND_PRESETS[prefs.theme];
  const isPreset = (p: (typeof presets)[number]["bg"]) =>
    bg.kind === p.kind &&
    bg.color === p.color &&
    (p.kind === "solid" || (bg.color2 === p.color2 && bg.angle === p.angle));
  const ratio = backgroundContrast(bg, prefs.theme);
  const css = backgroundCss(bg, prefs.theme) ?? "var(--bg-main)";

  return (
    <Row title="Background" hint="Behind the whole app, apart from settings.">
      <div
        className="overflow-hidden rounded-xl p-4 ring-1 ring-line"
        style={{ background: css }}
        aria-label="Background preview"
        role="img"
      >
        <div className="flex gap-3">
          <span className="size-9 shrink-0 rounded-full bg-accent" />
          <div className="min-w-0 leading-snug">
            <p className="text-[0.9375rem] font-semibold">
              Sam <span className="ml-1 text-xs font-normal text-faint">9:41 AM</span>
            </p>
            <p className="text-[0.9375rem]">This is how messages read on it.</p>
            <p className="text-[0.8125rem] text-muted">Muted text looks like this.</p>
          </div>
        </div>
      </div>

      <div className="mt-3 flex flex-wrap gap-2.5" role="radiogroup" aria-label="Background presets">
        <Swatch
          label="Theme default"
          selected={bg.kind === "default"}
          style={{ background: "var(--bg-main)" }}
          onClick={() => set({ kind: "default" }, true)}
        />
        {presets.map((p) => (
          <Swatch
            key={p.name}
            label={p.name}
            selected={isPreset(p.bg)}
            style={{
              background:
                p.bg.kind === "gradient"
                  ? `linear-gradient(${p.bg.angle}deg, ${p.bg.color}, ${p.bg.color2})`
                  : p.bg.color,
            }}
            onClick={() => set({ ...p.bg }, true)}
          />
        ))}
      </div>

      <div className="mt-4">
        <Segmented
          value={bg.kind}
          options={[
            { value: "default", label: "Default" },
            { value: "solid", label: "Solid" },
            { value: "gradient", label: "Gradient" },
          ]}
          onChange={(kind) => set({ kind }, true)}
        />
      </div>

      {bg.kind !== "default" && (
        <div className="mt-4 flex flex-col gap-4">
          <div className="flex flex-wrap gap-3">
            <ColorInput
              label={bg.kind === "gradient" ? "From" : "Colour"}
              value={bg.color}
              onChange={(color) => set({ color })}
            />
            {bg.kind === "gradient" && (
              <ColorInput label="To" value={bg.color2} onChange={(color2) => set({ color2 })} />
            )}
          </div>
          {bg.kind === "gradient" && (
            <Slider
              label="Direction"
              value={bg.angle}
              min={0}
              max={355}
              step={5}
              unit="°"
              onChange={(angle) => set({ angle })}
            />
          )}
          <Slider label="Dim" value={bg.dim} min={0} max={80} step={5} unit="%" onChange={(dim) => set({ dim })} />
          {ratio < 4.5 && (
            <p
              role="status"
              className="flex items-start gap-2 rounded-lg bg-idle/12 px-3 py-2.5 text-sm text-fg ring-1 ring-idle/30"
            >
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-idle" />
              Text may be hard to read on this background. Raise Dim, pick darker colours
              {prefs.theme === "dark" ? "" : " (lighter, in the light theme)"}, or switch theme.
            </p>
          )}
        </div>
      )}
    </Row>
  );
}

function Swatch({
  label,
  selected,
  style,
  onClick,
}: {
  label: string;
  selected: boolean;
  style: React.CSSProperties;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      aria-label={label}
      title={label}
      onClick={onClick}
      style={style}
      className={clsx(
        "grid h-10 w-14 place-items-center rounded-lg ring-1 transition-transform hover:scale-105",
        selected ? "ring-2 ring-accent" : "ring-line",
      )}
    >
      {selected && <Check className="size-4 text-fg drop-shadow" strokeWidth={3} />}
    </button>
  );
}

function ColorInput({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="flex h-10 cursor-pointer items-center gap-2.5 rounded-lg bg-rail pr-3 pl-2 text-sm ring-1 ring-line">
      <input
        type="color"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="size-7 cursor-pointer rounded-md border-0 bg-transparent p-0"
      />
      <span className="font-medium">{label}</span>
      <span className="text-faint tabular-nums">{value}</span>
    </label>
  );
}

function Slider({
  label,
  value,
  min,
  max,
  step,
  unit,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  unit: string;
  onChange: (v: number) => void;
}) {
  return (
    <label className="block">
      <span className="flex justify-between text-[0.8125rem]">
        <span className="font-semibold text-muted">{label}</span>
        <span className="text-faint tabular-nums">
          {value}
          {unit}
        </span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="mt-1.5 w-full accent-[var(--accent)]"
      />
    </label>
  );
}

function Row({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="mt-7 border-t border-line pt-6">
      <div className="mb-3 flex items-baseline justify-between gap-4">
        <h3 className="text-[0.9375rem] font-semibold">{title}</h3>
        {hint && <span className="text-[0.8125rem] text-faint">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

function Segmented<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <div role="radiogroup" className="inline-flex rounded-lg bg-rail p-1">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={value === o.value}
          onClick={() => onChange(o.value)}
          className={clsx(
            "rounded-md px-4 py-1.5 text-sm font-medium transition-colors",
            value === o.value ? "bg-raised text-fg shadow-sm" : "text-muted hover:text-fg",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={clsx("relative h-6 w-11 rounded-full transition-colors", checked ? "bg-accent" : "bg-line")}
    >
      <span
        className={clsx(
          "absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform",
          checked && "translate-x-5",
        )}
      />
    </button>
  );
}
