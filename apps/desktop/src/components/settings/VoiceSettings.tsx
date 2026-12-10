import { AlertTriangle, Mic } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, onNativeVoiceLevel } from "../../lib/ipc";
import { applyVolumes, changeInput, changeOutput, detectVoiceBackend, listDevices, voiceSupport, type Devices } from "../../lib/voice/engine";
import { toast } from "../../stores/toast";
import { useVoice } from "../../stores/voice";
import { Button } from "../ui/Field";

const select = "mt-1 w-full rounded-lg border border-line bg-main px-3 py-2 text-sm";

export function VoiceSettings() {
  const s = useVoice((v) => v.settings);
  const configure = useVoice((v) => v.configure);
  useVoice((v) => v.native); // re-render once we know which engine makes the calls
  const support = voiceSupport();
  const [devices, setDevices] = useState<Devices | null>(null);
  const [report, setReport] = useState<string | null>(null);
  useEffect(() => {
    void detectVoiceBackend();
    api.voiceWebViewReport().then(setReport).catch((e) => console.warn("couldn't read the web view report:", e));
  }, []);

  const refresh = useCallback(() => {
    if (!support.microphone) return;
    listDevices()
      .then(setDevices)
      .catch((e) => toast.error(`Couldn't list your audio devices. ${e instanceof Error ? e.message : e}`));
  }, [support.microphone]);
  useEffect(() => {
    refresh();
    navigator.mediaDevices?.addEventListener?.("devicechange", refresh);
    return () => navigator.mediaDevices?.removeEventListener?.("devicechange", refresh);
  }, [refresh]);

  const pick = async (fn: () => Promise<void>) => {
    try {
      await fn();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
  };
  const toggle = (key: "echoCancellation" | "noiseSuppression" | "autoGainControl", label: string, help: string) => (
    <li className="flex items-center gap-4 px-4 py-3" key={key}>
      <div className="min-w-0 flex-1">
        <p className="font-medium">{label}</p>
        <p className="text-sm text-muted">{help}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={s[key]}
        aria-label={label}
        onClick={() => configure({ [key]: !s[key] })}
        className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${s[key] ? "bg-accent" : "bg-hover ring-1 ring-line"}`}
      >
        <span className={`absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform ${s[key] ? "translate-x-5" : ""}`} />
      </button>
    </li>
  );

  return (
    <div className="max-w-xl">
      <h2 className="font-display text-2xl font-semibold tracking-tight">Voice &amp; video</h2>
      {support.problem && (
        <p role="alert" className="mt-4 flex gap-2 rounded-lg bg-dnd/10 px-3 py-2 text-sm text-dnd">
          <AlertTriangle aria-hidden className="mt-0.5 size-4 shrink-0" />
          {support.problem}
        </p>
      )}
      {report && (
        <p className="selectable mt-3 text-xs text-muted">
          {report}. WebRTC in this web view: {support.webrtc ? "available" : "missing"}.
          {support.native && " ECHO makes voice calls itself instead."}
        </p>
      )}
      <div className="mt-6 grid gap-4">
        <label className="block text-sm font-medium">
          Microphone
          <select
            className={select}
            value={s.inputDeviceId}
            disabled={!support.microphone}
            onChange={(e) => void pick(() => changeInput(e.target.value))}
          >
            <option value="">System default</option>
            {devices?.inputs
              .filter((d) => d.deviceId && d.deviceId !== "default")
              .map((d, i) => (
                <option key={d.deviceId} value={d.deviceId}>
                  {d.label || `Microphone ${i + 1}`}
                </option>
              ))}
          </select>
        </label>
        <label className="block text-sm font-medium">
          Speaker
          <select
            className={select}
            value={s.outputDeviceId}
            disabled={!support.chooseSpeaker}
            onChange={(e) => void pick(() => changeOutput(e.target.value))}
          >
            <option value="">System default</option>
            {devices?.outputs
              .filter((d) => d.deviceId && d.deviceId !== "default")
              .map((d, i) => (
                <option key={d.deviceId} value={d.deviceId}>
                  {d.label || `Speaker ${i + 1}`}
                </option>
              ))}
          </select>
          {!support.chooseSpeaker && (
            <span className="mt-1 block text-xs font-normal text-muted">
              This system's web view can't choose a speaker, so ECHO uses your system's default output.
            </span>
          )}
        </label>
        {devices && !devices.named && support.microphone && !support.native && (
          <p className="text-sm text-muted">
            Device names stay hidden until ECHO has been allowed to use a microphone. Press “Test microphone” and allow it.
          </p>
        )}
        <label className="block text-sm font-medium">
          Volume
          <div className="mt-1 flex items-center gap-3">
            <input
              type="range"
              min={0}
              max={100}
              value={s.outputVolume}
              onChange={(e) => {
                configure({ outputVolume: Number(e.target.value) });
                applyVolumes();
              }}
              className="min-w-0 flex-1 accent-accent"
            />
            <span className="w-10 text-right text-sm tabular-nums text-muted">{s.outputVolume}%</span>
          </div>
        </label>
        <MicTest onNamed={refresh} native={support.native} />
      </div>
      {support.native ? (
        <p className="mt-6 rounded-lg bg-hover px-3 py-2 text-sm text-muted">
          This system's web view can't make voice calls, so ECHO makes them itself. That engine has no echo cancellation, noise suppression or automatic volume: use headphones so others don't hear themselves through your speakers.
        </p>
      ) : (
      <>
      <ul className="mt-6 flex flex-col divide-y divide-line rounded-xl border border-line">
        {toggle("echoCancellation", "Echo cancellation", "Stops others hearing themselves through your speakers.")}
        {toggle("noiseSuppression", "Noise suppression", "Reduces steady background noise like fans.")}
        {toggle("autoGainControl", "Automatic volume", "Evens out a quiet or loud microphone.")}
      </ul>
      <p className="mt-4 text-sm text-muted">
        Changes to these three apply the next time you join a voice channel. The microphone and speaker apply right away.
      </p>
      </>
      )}
    </div>
  );
}

/** Opens the microphone and shows its level against the speaking sensitivity. */
function MicTest({ onNamed, native }: { onNamed: () => void; native: boolean }) {
  const sensitivity = useVoice((v) => v.settings.sensitivity);
  const configure = useVoice((v) => v.configure);
  const [on, setOn] = useState(false);
  const [level, setLevel] = useState(0);
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  const startNative = async () => {
    try {
      const off = await onNativeVoiceLevel((l) => setLevel(l));
      try {
        await api.nativeVoiceTestStart(useVoice.getState().settings.inputDeviceId);
      } catch (e) {
        off();
        throw e;
      }
      stop.current = () => {
        off();
        api.nativeVoiceTestStop().catch((e) => console.warn("couldn't stop the microphone test:", e));
        setOn(false);
        setLevel(0);
        stop.current = null;
      };
      setOn(true);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : `Couldn't open the microphone. ${String((e as { message?: string })?.message ?? e)}`);
    }
  };

  const start = async () => {
    if (native) return startNative();
    const st = useVoice.getState().settings;
    try {
      const audio: MediaTrackConstraints = {
        echoCancellation: st.echoCancellation,
        noiseSuppression: st.noiseSuppression,
        autoGainControl: st.autoGainControl,
      };
      if (st.inputDeviceId) audio.deviceId = { exact: st.inputDeviceId };
      const stream = await navigator.mediaDevices.getUserMedia({ audio });
      const ctx = new AudioContext();
      const an = ctx.createAnalyser();
      an.fftSize = 512;
      ctx.createMediaStreamSource(stream).connect(an);
      const buf = new Float32Array(an.fftSize);
      const t = setInterval(() => {
        an.getFloatTimeDomainData(buf);
        let sum = 0;
        for (const v of buf) sum += v * v;
        setLevel(Math.min(1, Math.sqrt(sum / buf.length) / 0.1));
      }, 80);
      stop.current = () => {
        clearInterval(t);
        stream.getTracks().forEach((x) => x.stop());
        void ctx.close().catch(() => {});
        setOn(false);
        setLevel(0);
        stop.current = null;
      };
      setOn(true);
      onNamed();
    } catch (e) {
      const name = e instanceof DOMException ? e.name : "";
      toast.error(
        name === "NotAllowedError"
          ? "Microphone access was blocked. Allow it for ECHO in your system's privacy settings."
          : name === "NotFoundError"
            ? "No microphone was found."
            : `Couldn't open the microphone. ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  };
  // Same mapping as the speaking ring: 0 → loud voice needed, 100 → whisper.
  const threshold = (0.1 - (sensitivity / 100) * 0.095) / 0.1;
  return (
    <div>
      <div className="flex items-center gap-3">
        <Button tone="ghost" onClick={() => (on ? stop.current?.() : void start())}>
          <Mic className="mr-1.5 size-4" /> {on ? "Stop test" : "Test microphone"}
        </Button>
        <div className="relative h-2 min-w-0 flex-1 overflow-hidden rounded-full bg-hover" role="meter" aria-label="Microphone level" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
          <div className={`h-full rounded-full ${level > threshold ? "bg-ok" : "bg-faint"}`} style={{ width: `${level * 100}%` }} />
          <div className="absolute inset-y-0 w-0.5 bg-fg/70" style={{ left: `${threshold * 100}%` }} />
        </div>
      </div>
      <label className="mt-3 block text-sm font-medium">
        Speaking sensitivity
        <div className="mt-1 flex items-center gap-3">
          <input
            type="range"
            min={0}
            max={100}
            value={sensitivity}
            onChange={(e) => configure({ sensitivity: Number(e.target.value) })}
            className="min-w-0 flex-1 accent-accent"
          />
          <span className="w-10 text-right text-sm tabular-nums text-muted">{sensitivity}</span>
        </div>
        <span className="mt-1 block text-xs font-normal text-muted">
          Sets when your ring lights up for others to see. Everyone hears you either way; use Mute to stop sending sound.
        </span>
      </label>
    </div>
  );
}
