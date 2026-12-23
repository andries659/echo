import clsx from "clsx";
import { ArrowLeft, Check, Pencil } from "lucide-react";
import { useState } from "react";
import { api } from "../../lib/ipc";
import { type FieldErrors, splitError } from "../../lib/formErrors";
import { hostOf, useConnection } from "../../stores/connection";
import { usePrefs } from "../../stores/prefs";
import { toast } from "../../stores/toast";
import { STATUS_COPY } from "../ui/ConnectionPill";
import { Button, Field, FormError } from "../ui/Field";
import { EchoMark } from "../ui/Logo";

type Mode = "login" | "register" | "forgot" | "reset";

const PASSWORD_MIN = 8;

/** Shown whenever nobody is signed in. `reason` explains why, if the core gave one. */
export function AuthScreen({ reason }: { reason: string | null }) {
  const [mode, setMode] = useState<Mode>("login");
  const [email, setEmail] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const go = (next: Mode, note: string | null = null) => {
    setMode(next);
    setNotice(note);
  };

  return (
    <div className="flex h-full bg-main surface-main">
      <aside className="relative hidden w-[38%] max-w-md shrink-0 overflow-hidden bg-rail surface-rail md:block" aria-hidden="true">
        <Ripples />
        <div className="absolute bottom-10 left-10 right-10">
          <p className="font-display text-3xl font-semibold tracking-tight">ECHO</p>
          <p className="mt-2 max-w-xs leading-relaxed text-muted">
            Your communities, your conversations, on a server you choose.
          </p>
        </div>
      </aside>

      <main className="flex min-w-0 flex-1 flex-col overflow-y-auto">
        <div className="mx-auto flex w-full max-w-sm flex-1 flex-col justify-center px-6 py-10">
          <EchoMark className="size-10 text-accent md:hidden" />
          {mode === "login" && (
            <Login
              email={email}
              setEmail={setEmail}
              banner={notice ?? reason}
              bannerTone={notice ? "ok" : "warn"}
              onRegister={() => go("register")}
              onForgot={() => go("forgot")}
            />
          )}
          {mode === "register" && <Register email={email} setEmail={setEmail} onLogin={() => go("login")} />}
          {mode === "forgot" && (
            <Forgot
              email={email}
              setEmail={setEmail}
              onBack={() => go("login")}
              onSent={() => go("reset", `If an account uses ${email.trim()}, a reset code is on its way.`)}
              onHaveCode={() => go("reset")}
            />
          )}
          {mode === "reset" && (
            <Reset
              notice={notice}
              onBack={() => go("forgot")}
              onDone={() => go("login", "Password changed. Sign in with your new password.")}
            />
          )}
        </div>
        <ServerRow />
      </main>
    </div>
  );
}

// ─────────────────────────── forms ───────────────────────────

function Login({
  email,
  setEmail,
  banner,
  bannerTone,
  onRegister,
  onForgot,
}: {
  email: string;
  setEmail: (v: string) => void;
  banner: string | null;
  bannerTone: "ok" | "warn";
  onRegister: () => void;
  onForgot: () => void;
}) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);
  // Why you were signed out stops mattering once you try again.
  const [bannerSeen, setBannerSeen] = useState(false);

  const submit = async () => {
    setBannerSeen(true);
    const local: FieldErrors = {};
    if (!email.trim()) local.email = "Enter your email.";
    if (!password) local.password = "Enter your password.";
    setErrs(local);
    setFormErr(null);
    if (Object.keys(local).length) return;
    setBusy(true);
    try {
      await api.login(email.trim(), password);
      // The core publishes SignedIn; App swaps screens on that event.
    } catch (e) {
      const s = splitError(e, ["email", "password"]);
      setErrs(s.fields);
      setFormErr(s.form);
      setBusy(false);
    }
  };

  return (
    <Form title="Welcome back" subtitle="Sign in to pick up where you left off." onSubmit={submit}>
      {banner && !bannerSeen && <Banner tone={bannerTone}>{banner}</Banner>}
      <FormError message={formErr} />
      <Field
        label="Email"
        type="email"
        autoComplete="username"
        autoFocus
        value={email}
        onChange={(e) => setEmail(e.target.value)}
        error={errs.email}
      />
      <div>
        <Field
          label="Password"
          reveal
          autoComplete="current-password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          error={errs.password}
        />
        <button type="button" onClick={onForgot} className="mt-1.5 text-[0.8125rem] font-medium text-accent hover:underline">
          Forgot your password?
        </button>
      </div>
      <Button type="submit" busy={busy} className="mt-2 w-full">
        {busy ? "Signing in…" : "Sign in"}
      </Button>
      <p className="text-center text-sm text-muted">
        New here?{" "}
        <button type="button" onClick={onRegister} className="font-semibold text-accent hover:underline">
          Create an account
        </button>
      </p>
    </Form>
  );
}

function Register({ email, setEmail, onLogin }: { email: string; setEmail: (v: string) => void; onLogin: () => void }) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const submit = async () => {
    const local: FieldErrors = {};
    if (!email.trim()) local.email = "Enter your email.";
    if (!username.trim()) local.username = "Pick a username.";
    if (password.length < PASSWORD_MIN) local.password = `Use at least ${PASSWORD_MIN} characters.`;
    setErrs(local);
    setFormErr(null);
    if (Object.keys(local).length) return;
    setBusy(true);
    try {
      await api.register(email.trim(), username.trim(), password);
    } catch (e) {
      const s = splitError(e, ["email", "username", "password"], { email_taken: "email" });
      setErrs(s.fields);
      setFormErr(s.form);
      setBusy(false);
    }
  };

  return (
    <Form title="Create your account" subtitle="It takes a few seconds." onSubmit={submit}>
      <FormError message={formErr} />
      <Field
        label="Email"
        type="email"
        autoComplete="email"
        autoFocus
        value={email}
        onChange={(e) => setEmail(e.target.value)}
        error={errs.email}
      />
      <Field
        label="Username"
        autoComplete="username"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
        error={errs.username}
        hint="Letters, numbers, dots and underscores. You can change it later."
      />
      <Field
        label="Password"
        reveal
        autoComplete="new-password"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        error={errs.password}
        hint={`At least ${PASSWORD_MIN} characters.`}
      />
      <Button type="submit" busy={busy} className="mt-2 w-full">
        {busy ? "Creating account…" : "Create account"}
      </Button>
      <p className="text-center text-sm text-muted">
        Already have an account?{" "}
        <button type="button" onClick={onLogin} className="font-semibold text-accent hover:underline">
          Sign in
        </button>
      </p>
    </Form>
  );
}

function Forgot({
  email,
  setEmail,
  onBack,
  onSent,
  onHaveCode,
}: {
  email: string;
  setEmail: (v: string) => void;
  onBack: () => void;
  onSent: () => void;
  onHaveCode: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const submit = async () => {
    setFormErr(null);
    if (!email.trim()) return setErrs({ email: "Enter the email you signed up with." });
    setErrs({});
    setBusy(true);
    try {
      await api.requestReset(email.trim());
      onSent();
    } catch (e) {
      const s = splitError(e, ["email"]);
      setErrs(s.fields);
      setFormErr(s.form);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Form
      title="Reset your password"
      subtitle="We'll email you a code. It works once and expires after 30 minutes."
      onSubmit={submit}
      onBack={onBack}
    >
      <FormError message={formErr} />
      <Field
        label="Email"
        type="email"
        autoComplete="username"
        autoFocus
        value={email}
        onChange={(e) => setEmail(e.target.value)}
        error={errs.email}
      />
      <Button type="submit" busy={busy} className="mt-2 w-full">
        {busy ? "Sending…" : "Send reset code"}
      </Button>
      <button type="button" onClick={onHaveCode} className="text-center text-sm font-medium text-accent hover:underline">
        I already have a code
      </button>
    </Form>
  );
}

function Reset({ notice, onBack, onDone }: { notice: string | null; onBack: () => void; onDone: () => void }) {
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [errs, setErrs] = useState<FieldErrors>({});
  const [formErr, setFormErr] = useState<string | null>(null);

  const submit = async () => {
    const local: FieldErrors = {};
    if (!code.trim()) local.token = "Paste the code from the email.";
    if (password.length < PASSWORD_MIN) local.new_password = `Use at least ${PASSWORD_MIN} characters.`;
    setErrs(local);
    setFormErr(null);
    if (Object.keys(local).length) return;
    setBusy(true);
    try {
      await api.resetPassword(code.trim(), password);
      onDone();
    } catch (e) {
      const s = splitError(e, ["token", "new_password"]);
      setErrs(s.fields);
      setFormErr(s.form);
      setBusy(false);
    }
  };

  return (
    <Form
      title="Choose a new password"
      subtitle="Every device signed in to this account will be signed out."
      onSubmit={submit}
      onBack={onBack}
    >
      {notice && <Banner tone="ok">{notice}</Banner>}
      <FormError message={formErr} />
      <Field
        label="Reset code"
        autoComplete="one-time-code"
        autoFocus
        value={code}
        onChange={(e) => setCode(e.target.value)}
        error={errs.token}
      />
      <Field
        label="New password"
        reveal
        autoComplete="new-password"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        error={errs.new_password}
        hint={`At least ${PASSWORD_MIN} characters.`}
      />
      <Button type="submit" busy={busy} className="mt-2 w-full">
        {busy ? "Saving…" : "Set new password"}
      </Button>
    </Form>
  );
}

// ─────────────────────────── pieces ───────────────────────────

function Form({
  title,
  subtitle,
  onSubmit,
  onBack,
  children,
}: {
  title: string;
  subtitle: string;
  onSubmit: () => void;
  onBack?: () => void;
  children: React.ReactNode;
}) {
  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit();
      }}
      className="pop-in"
    >
      {onBack && (
        <button
          type="button"
          onClick={onBack}
          className="-ml-1 mb-5 flex items-center gap-1 text-sm font-medium text-muted hover:text-fg"
        >
          <ArrowLeft className="size-4" />
          Back
        </button>
      )}
      <h1 className="mt-6 font-display text-[1.75rem] font-semibold leading-tight tracking-tight md:mt-0">{title}</h1>
      <p className="mt-1.5 text-[0.9375rem] text-muted">{subtitle}</p>
      <div className="mt-7 flex flex-col gap-4">{children}</div>
    </form>
  );
}

function Banner({ tone, children }: { tone: "ok" | "warn"; children: React.ReactNode }) {
  return (
    <p
      role="status"
      className={clsx(
        "selectable rounded-lg px-3 py-2.5 text-sm leading-relaxed ring-1",
        tone === "ok" ? "bg-ok/10 text-fg ring-ok/30" : "bg-idle/10 text-fg ring-idle/35",
      )}
    >
      {children}
    </p>
  );
}

/** Which server you're signing in to, with an inline way to change it. */
function ServerRow() {
  const prefs = usePrefs((s) => s.prefs)!;
  const update = usePrefs((s) => s.update);
  const state = useConnection((s) => s.state);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(prefs.server_url);
  const [saving, setSaving] = useState(false);
  const status = state?.status ?? "connecting";

  const save = async () => {
    const next = draft.trim();
    if (next === prefs.server_url) return setEditing(false);
    setSaving(true);
    const ok = await update({ server_url: next });
    setSaving(false);
    if (ok) {
      setEditing(false);
      toast.success(`Now using ${hostOf(next)}.`);
    }
  };

  return (
    <div className="border-t border-line px-6 py-3">
      {editing ? (
        <form
          className="mx-auto flex max-w-sm gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <input
            aria-label="Server address"
            autoFocus
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setEditing(false)}
            spellCheck={false}
            className="selectable h-8 min-w-0 flex-1 rounded-md bg-rail px-2.5 text-sm ring-1 ring-line outline-none focus:ring-2 focus:ring-accent"
          />
          <button
            type="submit"
            disabled={saving}
            aria-label="Save server address"
            className="grid size-8 place-items-center rounded-md bg-accent text-on-accent disabled:opacity-50"
          >
            <Check className="size-4" />
          </button>
        </form>
      ) : (
        <div className="mx-auto flex max-w-sm items-center gap-2 text-[0.8125rem] text-muted">
          <span className={clsx("size-2 shrink-0 rounded-full", STATUS_COPY[status].dot)} />
          <span className="min-w-0 truncate" title={state?.error ?? undefined}>
            {STATUS_COPY[status].label} · {hostOf(prefs.server_url)}
          </span>
          <button
            type="button"
            onClick={() => {
              setDraft(prefs.server_url);
              setEditing(true);
            }}
            className="ml-auto flex shrink-0 items-center gap-1 font-medium hover:text-fg"
          >
            <Pencil className="size-3" />
            Change server
          </button>
        </div>
      )}
    </div>
  );
}

/** The brand panel's one moment: the mark's echoes keep travelling outward. */
function Ripples() {
  return (
    <div className="absolute inset-0 grid place-items-center">
      <div className="relative grid size-40 place-items-center text-accent">
        {[0, 1, 2, 3].map((i) => (
          <span
            key={i}
            className="echo-ripple absolute inset-0 rounded-full border-2 border-accent/50"
            style={{ animationDelay: `${i * 1.4}s` }}
          />
        ))}
        <EchoMark className="relative size-24" />
      </div>
    </div>
  );
}
