import { KeyRound, X } from "lucide-react";
import { useState } from "react";

/** Shown when the OS keyring couldn't store the sign-in. */
export function KeyringBanner() {
  const [hidden, setHidden] = useState(false);
  if (hidden) return null;
  return (
    <div role="status" className="flex items-center gap-3 border-b border-idle/30 bg-idle/12 px-4 py-2 text-sm">
      <KeyRound className="size-4 shrink-0 text-idle" />
      <p className="selectable min-w-0 flex-1">
        You'll need to sign in again next time. ECHO couldn't reach{" "}
        {/Android/i.test(navigator.userAgent)
          ? "the Android Keystore"
          : "a system keyring (GNOME Keyring or KWallet)"}{" "}
        to keep your sign-in safely.
      </p>
      <button
        type="button"
        onClick={() => setHidden(true)}
        aria-label="Dismiss"
        className="grid size-6 shrink-0 place-items-center rounded text-muted hover:bg-hover hover:text-fg"
      >
        <X className="size-4" />
      </button>
    </div>
  );
}
