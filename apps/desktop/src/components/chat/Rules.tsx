import { ArrowDown, ArrowUp, CircleHelp, Plus, ScrollText, Trash2 } from "lucide-react";
import { useState } from "react";
import { CARD, formatRules, type CardKind, type Rule, type Rules } from "../../lib/rules";
import { MESSAGE_MAX, type GuildEmoji } from "../../lib/types";
import { Dialog } from "../ui/Dialog";
import { Button, FormError } from "../ui/Field";
import { MessageText } from "./MessageText";

const updatedFmt = new Intl.DateTimeFormat("en-US", { dateStyle: "long" });

export function RulesCard({ kind, data, guildId, emojis, updatedAt }: { kind: CardKind; data: Rules; guildId?: string; emojis?: GuildEmoji[]; updatedAt?: number | null }) {
  const text = (t: string) => <MessageText text={t} guildId={guildId} emojis={emojis} />;
  const Icon = kind === "faq" ? CircleHelp : ScrollText;
  return (
    <div className="zoom-in selectable mt-1 w-full max-w-2xl overflow-hidden rounded-xl bg-rail break-words ring-1 ring-line">
      <div className="flex items-center gap-3 border-b border-line bg-accent-soft px-4 py-3">
        <Icon className="size-5 shrink-0 text-accent" />
        <h3 className="min-w-0 font-display text-lg font-semibold">{text(data.title)}</h3>
        {updatedAt && (
          <time dateTime={new Date(updatedAt).toISOString()} title={new Date(updatedAt).toLocaleString("en-US")} className="ml-auto shrink-0 text-right text-xs text-muted">
            Updated on {updatedFmt.format(updatedAt)}
          </time>
        )}
      </div>
      <div className="space-y-4 p-4">
        {data.intro && <p className="whitespace-pre-wrap text-muted">{text(data.intro)}</p>}
        <ol className="stagger space-y-3">
          {data.rules.map((r, i) => (
            <li key={i} className="flex gap-3">
              <span className="grid size-6 shrink-0 place-items-center rounded-full bg-accent text-xs font-bold text-on-accent">{kind === "faq" ? "Q" : i + 1}</span>
              <div className="min-w-0">
                <p className="font-semibold">{text(r.title)}</p>
                {r.description && <p className="whitespace-pre-wrap text-muted">{text(r.description)}</p>}
              </div>
            </li>
          ))}
        </ol>
      </div>
    </div>
  );
}

type Row = Rule & { key: number };
type Draft = { title: string; intro: string; rules: Row[] };

let nextKey = 0;
const row = (r: Rule = { title: "", description: "" }): Row => ({ ...r, key: nextKey++ });
/** Unsent rules survive closing the dialog or switching channels. */
const saved = new Map<string, Draft>();

const input = "selectable w-full rounded-lg bg-rail px-3 py-2 text-base ring-1 ring-line outline-none focus:ring-2 focus:ring-accent";
const icon = "grid size-9 place-items-center rounded-lg text-muted hover:bg-hover hover:text-fg disabled:opacity-30";

interface FormProps {
  kind: CardKind;
  draftKey: string;
  /** The rules being edited; leave out when posting new ones. */
  initial?: Rules;
  submitLabel: string;
  onSubmit: (content: string) => void | Promise<void>;
  onClose: () => void;
}

export function RulesDialog(props: FormProps) {
  return (
    <Dialog title={props.initial ? CARD[props.kind].edit : CARD[props.kind].setup} onClose={props.onClose} width={560}>
      <RulesForm {...props} />
    </Dialog>
  );
}

function RulesForm({ kind, draftKey, initial, submitLabel, onSubmit, onClose }: FormProps) {
  const words = CARD[kind];
  const [draft, setDraft] = useState<Draft>(
    () =>
      saved.get(draftKey) ?? {
        title: initial?.title ?? words.title,
        intro: initial?.intro ?? "",
        rules: initial?.rules.length ? initial.rules.map(row) : [row()],
      },
  );
  const [preview, setPreview] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const change = (patch: Partial<Draft>) => {
    const next = { ...draft, ...patch };
    saved.set(draftKey, next);
    setDraft(next);
  };
  const { rules } = draft;
  const update = (key: number, patch: Partial<Rule>) => change({ rules: rules.map((r) => (r.key === key ? { ...r, ...patch } : r)) });
  const move = (from: number, to: number) => {
    const next = [...rules];
    next.splice(to, 0, ...next.splice(from, 1));
    change({ rules: next });
  };

  const filled = rules.filter((r) => r.title.trim() || r.description.trim());
  const content = formatRules({ ...draft, rules: filled }, kind);
  const length = [...content].length;
  const problem = !filled.length
    ? `Add at least one ${words.item.toLowerCase()}.`
    : filled.some((r) => !r.title.trim())
      ? `Every ${words.item.toLowerCase()} needs its ${words.name}.`
      : length > MESSAGE_MAX
        ? `${length - MESSAGE_MAX} characters too long.`
        : null;

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await onSubmit(content);
      saved.delete(draftKey);
      onClose();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div className="space-y-3">
      {preview ? (
        <RulesCard key="preview" kind={kind} data={{ title: draft.title.trim() || words.title, intro: draft.intro.trim(), rules: filled }} />
      ) : (
        <>
          <label className="block text-sm font-semibold text-muted">
            Title
            <input className={`${input} mt-1 font-normal text-fg`} value={draft.title} maxLength={80} onChange={(e) => change({ title: e.target.value })} />
          </label>
          <label className="block text-sm font-semibold text-muted">
            Intro (optional)
            <textarea className={`${input} mt-1 font-normal text-fg`} rows={2} value={draft.intro} placeholder="Welcome to the server!" onChange={(e) => change({ intro: e.target.value })} />
          </label>
          {rules.map((r, i) => (
            <fieldset key={r.key} className="pop-in min-w-0 space-y-2 rounded-xl p-2 ring-1 ring-line">
              <div className="flex items-center">
                <span className="mr-auto pl-1 text-sm font-semibold">{words.item} {i + 1}</span>
                <button type="button" className={icon} aria-label="Move up" disabled={i === 0} onClick={() => move(i, i - 1)}>
                  <ArrowUp className="size-4" />
                </button>
                <button type="button" className={icon} aria-label="Move down" disabled={i === rules.length - 1} onClick={() => move(i, i + 1)}>
                  <ArrowDown className="size-4" />
                </button>
                <button type="button" className={icon} aria-label={`Remove ${words.item.toLowerCase()}`} disabled={rules.length === 1} onClick={() => change({ rules: rules.filter((x) => x.key !== r.key) })}>
                  <Trash2 className="size-4" />
                </button>
              </div>
              <input className={input} aria-label={`${words.item} ${i + 1} ${words.name}`} value={r.title} maxLength={100} placeholder={words.example} onChange={(e) => update(r.key, { title: e.target.value })} />
              <textarea className={input} aria-label={`${words.item} ${i + 1} details`} rows={2} value={r.description} placeholder={words.details} onChange={(e) => update(r.key, { description: e.target.value })} />
            </fieldset>
          ))}
          <Button type="button" tone="ghost" className="w-full" onClick={() => change({ rules: [...rules, row()] })}>
            <Plus className="size-4" /> Add {words.item.toLowerCase()}
          </Button>
        </>
      )}
      <FormError message={error} />
      <p role="status" className="text-sm text-faint">{problem}</p>
      <div className="flex justify-end gap-2">
        <Button type="button" tone="ghost" onClick={() => setPreview(!preview)}>{preview ? "Back to editing" : "Preview"}</Button>
        <Button type="button" busy={busy} disabled={!!problem} onClick={submit}>{submitLabel}</Button>
      </div>
    </div>
  );
}

/** Takes the message box's place in a rules or FAQ channel. */
export function RulesBar({ kind, draftKey, onSend, onPlain }: { kind: CardKind; draftKey: string; onSend: (content: string) => void; onPlain: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="mx-2 mb-2 flex flex-wrap items-center gap-3 rounded-xl bg-rail px-4 py-3 ring-1 ring-line sm:mx-4 sm:mb-4">
      <ScrollText className="size-5 shrink-0 text-accent" />
      <p className="min-w-48 flex-1 text-sm text-muted">{CARD[kind].bar}</p>
      <button type="button" className="h-10 text-sm font-semibold text-muted hover:text-fg" onClick={onPlain}>Plain message</button>
      <Button type="button" onClick={() => setOpen(true)}>
        <ScrollText className="size-4" /> {CARD[kind].post}
      </Button>
      {open && <RulesDialog draftKey={draftKey} kind={kind} submitLabel={CARD[kind].post} onSubmit={onSend} onClose={() => setOpen(false)} />}
    </div>
  );
}
