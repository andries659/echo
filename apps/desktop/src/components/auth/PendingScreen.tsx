import { CloudOff } from "lucide-react";
import { useState } from "react";
import { api } from "../../lib/ipc";
import { useConnection } from "../../stores/connection";
import { toast } from "../../stores/toast";
import { Button } from "../ui/Field";

/**
 * A saved sign-in exists but the server can't confirm it yet (offline, or
 * the server is down). The core retries when the server comes back.
 */
export function PendingScreen({ message }: { message: string }) {
  const { checking, checkNow } = useConnection();
  const [leaving, setLeaving] = useState(false);

  const switchAccount = async () => {
    setLeaving(true);
    try {
      await api.logout();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
      setLeaving(false);
    }
  };

  return (
    <div className="grid h-full place-items-center bg-main surface-main p-8">
      <div className="pop-in max-w-sm text-center">
        <CloudOff className="mx-auto size-9 text-idle" />
        <h1 className="mt-5 font-display text-2xl font-semibold tracking-tight">Waiting for the server</h1>
        <p className="selectable mt-2 leading-relaxed text-muted">{message}</p>
        <p className="mt-1 text-sm text-faint">You'll be signed in automatically once it's reachable.</p>
        <div className="mt-7 flex flex-col gap-2">
          <Button onClick={checkNow} busy={checking}>
            {checking ? "Checking…" : "Try now"}
          </Button>
          <Button tone="ghost" onClick={switchAccount} busy={leaving}>
            Sign in with a different account
          </Button>
        </div>
      </div>
    </div>
  );
}
