// One direct WebRTC audio connection to each other person in the channel.
// The server only says who is there and passes the set-up messages along
// (docs/VOICE.md); the sound never goes through it.
//
// The web view makes the connections when it has WebRTC. When it doesn't (many
// Linux distributions build WebKitGTK without it), ECHO's Rust side makes them
// instead (src-tauri/src/native_voice). Who is in the channel, mute and deafen
// and the set-up messages stay here either way; the native branches below only
// hand the sound work over.
//
// Who calls whom: the person who joins last calls everyone already there, so
// two people can't call each other at the same moment.

import { useVoice } from "../../stores/voice";
import { useVoiceStates } from "../../stores/voiceStates";
import { toast } from "../../stores/toast";
import { api, IpcError, onNativeVoice, type NativeConfig, type NativeVoiceEvent } from "../ipc";
import type { IceServer, VoiceSignal, VoiceState } from "../types";

export class VoiceError extends Error {}

interface Peer {
  id: string;
  pc: RTCPeerConnection;
  audio: HTMLAudioElement;
  initiator: boolean;
  queued: RTCIceCandidateInit[];
  remoteSet: boolean;
  stopVad?: () => void;
}

interface Call {
  channelId: string;
  guildId: string;
  meId: string;
  ice: IceServer[];
  /** Web view only. */
  mic: MediaStream | null;
  ctx: AudioContext | null;
  /** The native engine handles the sound rather than the web view. */
  native: boolean;
  /** Native only: stops listening to its events. */
  stopNative: (() => void) | null;
  /** Native only: who has a connection with us. */
  nativePeers: Set<string>;
  peers: Map<string, Peer>;
  /** Setting up: signals that arrive before we're ready wait here. */
  early: { from: string; signal: VoiceSignal }[] | null;
  stopLocalVad: () => void;
}

let call: Call | null = null;
let joining = false;

// ── What this system can do ─────────────────────────────────────────────

export interface VoiceSupport {
  webrtc: boolean;
  /** ECHO makes the calls itself, because the web view can't. */
  native: boolean;
  microphone: boolean;
  chooseSpeaker: boolean;
  /** In words, when something is missing. */
  problem: string | null;
}

export function voiceSupport(): VoiceSupport {
  const webrtc = typeof RTCPeerConnection !== "undefined";
  const known = useVoice.getState().native;
  const native = !webrtc && known === true;
  const microphone = native || Boolean(navigator.mediaDevices?.getUserMedia);
  const chooseSpeaker = native || (typeof HTMLMediaElement !== "undefined" && "setSinkId" in HTMLMediaElement.prototype);
  let problem: string | null = null;
  if (!webrtc && known === false) {
    problem =
      "This system's web view has no WebRTC, and ECHO can't make voice calls itself on this system, so voice can't work here. See docs/VOICE.md.";
  } else if (webrtc && !microphone) {
    problem = "This system's web view can't use a microphone. On Linux, check that WebKitGTK was built with media stream support; see docs/VOICE.md.";
  }
  return { webrtc, native, microphone, chooseSpeaker, problem };
}

let detecting: Promise<void> | null = null;

/** Find out once whether ECHO's own engine is what makes the calls here. */
export function detectVoiceBackend(): Promise<void> {
  detecting ??= (async () => {
    if (typeof RTCPeerConnection !== "undefined") {
      useVoice.getState().setNative(false);
      return;
    }
    try {
      useVoice.getState().setNative(await api.nativeVoiceAvailable());
    } catch (e) {
      console.warn("couldn't ask whether ECHO can make voice calls itself:", e);
      useVoice.getState().setNative(false);
    }
  })();
  return detecting;
}

function micProblem(e: unknown): string {
  const name = e instanceof DOMException ? e.name : "";
  switch (name) {
    case "NotAllowedError":
    case "SecurityError":
      return "Microphone access was blocked. Allow it for ECHO in your system's privacy settings, then try again.";
    case "NotFoundError":
    case "OverconstrainedError":
      return "No microphone was found. Plug one in, or pick another in Settings → Voice & video.";
    case "NotReadableError":
    case "AbortError":
      return "The microphone is busy or unavailable. Close any other app using it and try again.";
    default:
      return `Couldn't open the microphone: ${e instanceof Error ? e.message : String(e)}`;
  }
}

async function openMic(): Promise<MediaStream> {
  const s = useVoice.getState().settings;
  const audio: MediaTrackConstraints = {
    echoCancellation: s.echoCancellation,
    noiseSuppression: s.noiseSuppression,
    autoGainControl: s.autoGainControl,
  };
  if (s.inputDeviceId) audio.deviceId = { exact: s.inputDeviceId };
  try {
    return await navigator.mediaDevices.getUserMedia({ audio });
  } catch (e) {
    // A remembered microphone that has been unplugged: say so, and fall back to the default.
    if (s.inputDeviceId && e instanceof DOMException && (e.name === "NotFoundError" || e.name === "OverconstrainedError")) {
      toast.error("The microphone you picked isn't connected, so ECHO is using the default one.");
      useVoice.getState().configure({ inputDeviceId: "" });
      return openMic();
    }
    throw new VoiceError(micProblem(e));
  }
}

// ── Speaking detection ──────────────────────────────────────────────────

/** Watches a stream's loudness and reports who is speaking. Returns a stop function. */
function watchLevel(ctx: AudioContext, stream: MediaStream, onChange: (on: boolean) => void): () => void {
  const source = ctx.createMediaStreamSource(stream);
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 512;
  source.connect(analyser);
  const buf = new Float32Array(analyser.fftSize);
  let on = false;
  let quietSince = 0;
  const timer = setInterval(() => {
    analyser.getFloatTimeDomainData(buf);
    let sum = 0;
    for (const v of buf) sum += v * v;
    const rms = Math.sqrt(sum / buf.length);
    // 0 sensitivity needs a loud voice (rms 0.1), 100 reacts to a whisper (0.005).
    const threshold = 0.1 - (useVoice.getState().settings.sensitivity / 100) * 0.095;
    const now = performance.now();
    if (rms > threshold) {
      quietSince = 0;
      if (!on) onChange((on = true));
    } else if (on) {
      quietSince ||= now;
      if (now - quietSince > 300) onChange((on = false));
    }
  }, 100);
  return () => {
    clearInterval(timer);
    source.disconnect();
    if (on) onChange(false);
  };
}

// ── Mute and deafen ─────────────────────────────────────────────────────

function me(): VoiceState | undefined {
  return call ? useVoiceStates.getState().byUser[call.meId] : undefined;
}

/** Who may be heard, by the server's word: not muted by yourself or a moderator, allowed to speak. */
function applyMicState() {
  if (!call) return;
  const v = me();
  const open = v ? !v.self_mute && !v.self_deafen && !v.server_mute && !v.server_deafen && v.can_speak : true;
  if (call.native) pushNative();
  else for (const t of call.mic?.getAudioTracks() ?? []) t.enabled = open;
}

/** Native engine: tell it who is audible, how loud, and whether the microphone is open. */
function pushNative() {
  const c = call;
  if (!c?.native) return;
  const v = me();
  const open = v ? !v.self_mute && !v.self_deafen && !v.server_mute && !v.server_deafen && v.can_speak : true;
  const mine = v;
  const deaf = Boolean(mine?.self_deafen || mine?.server_deafen);
  const s = useVoice.getState().settings;
  const peers: NativeConfig["peers"] = {};
  for (const [id, st] of Object.entries(useVoiceStates.getState().byUser)) {
    if (id === c.meId || st.channel_id !== c.channelId) continue;
    peers[id] = {
      gain: ((s.userVolumes[id] ?? 100) / 100) * (s.outputVolume / 100),
      muted: deaf || st.server_mute || !st.can_speak,
    };
  }
  api.nativeVoiceConfig({ mic_open: open, sensitivity: s.sensitivity, peers }).catch((e) => console.warn("couldn't update the native voice settings:", e));
}

/** Remote voices are heard unless you're deafened (by you or a moderator), or they are muted or may not speak. */
function applyRemote(peer: Peer) {
  const v = useVoiceStates.getState().byUser[peer.id];
  const mine = me();
  const deaf = Boolean(mine?.self_deafen || mine?.server_deafen);
  const silenced = Boolean(v && (v.server_mute || !v.can_speak));
  const s = useVoice.getState().settings;
  peer.audio.muted = deaf || silenced;
  peer.audio.volume = ((s.userVolumes[peer.id] ?? 100) / 100) * (s.outputVolume / 100);
}

export function applyVolumes() {
  if (call?.native) pushNative();
  else call?.peers.forEach(applyRemote);
}

// ── Connections ─────────────────────────────────────────────────────────

function send(channelId: string, to: string, signal: VoiceSignal) {
  api.voiceSignal(channelId, to, signal).catch((e) => {
    // The other person left, or we did, while this was in flight: nothing to do.
    // Anything else is worth knowing about.
    if (e instanceof IpcError && e.code === "not_in_voice") return;
    console.warn("couldn't pass a voice setup message on:", e);
  });
}

function makePeer(c: Call, id: string, initiator: boolean): Peer {
  const pc = new RTCPeerConnection({ iceServers: c.ice });
  const audio = new Audio();
  audio.autoplay = true;
  const out = useVoice.getState().settings.outputDeviceId;
  if (out) (audio as HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> }).setSinkId?.(out).catch((e) => console.warn("couldn't use the chosen speaker:", e));
  const peer: Peer = { id, pc, audio, initiator, queued: [], remoteSet: false };
  const track = c.mic?.getAudioTracks()[0];
  if (track && c.mic) pc.addTrack(track, c.mic);
  useVoice.getState().setPeer(id, "connecting");

  pc.onicecandidate = (e) => {
    if (e.candidate) send(c.channelId, id, { kind: "candidate", candidate: e.candidate.toJSON() });
  };
  pc.ontrack = (e) => {
    const stream = e.streams[0] ?? new MediaStream([e.track]);
    audio.srcObject = stream;
    applyRemote(peer);
    audio.play().catch((err) => console.warn("the browser wouldn't start a voice just yet:", err));
    peer.stopVad?.();
    if (c.ctx) peer.stopVad = watchLevel(c.ctx, stream, (on) => useVoice.getState().setSpeaking(id, on && !audio.muted));
  };
  pc.onconnectionstatechange = () => {
    const st = pc.connectionState;
    if (st === "connected") useVoice.getState().setPeer(id, "connected");
    else if (st === "failed") {
      useVoice.getState().setPeer(id, "failed");
      // The caller can start over with fresh routes; the other side waits for that.
      if (peer.initiator) pc.restartIce();
    } else if (st === "connecting" || st === "new") useVoice.getState().setPeer(id, "connecting");
  };
  pc.onnegotiationneeded = async () => {
    if (!peer.initiator) return;
    try {
      await pc.setLocalDescription();
      send(c.channelId, id, { kind: "offer", sdp: pc.localDescription!.sdp });
    } catch (e) {
      console.warn("couldn't make a voice offer:", e);
      useVoice.getState().setPeer(id, "failed");
    }
  };
  c.peers.set(id, peer);
  return peer;
}

function closePeer(c: Call, id: string) {
  if (c.native) {
    if (c.nativePeers.delete(id)) api.nativeVoiceDropPeer(id).catch((e) => console.warn("couldn't close a voice connection:", e));
    useVoice.getState().setPeer(id, null);
    useVoice.getState().setSpeaking(id, false);
    return;
  }
  const p = c.peers.get(id);
  if (!p) return;
  c.peers.delete(id);
  p.stopVad?.();
  p.pc.onicecandidate = p.pc.ontrack = p.pc.onconnectionstatechange = p.pc.onnegotiationneeded = null;
  p.pc.close();
  p.audio.srcObject = null;
  useVoice.getState().setPeer(id, null);
  useVoice.getState().setSpeaking(id, false);
}

async function flushCandidates(peer: Peer) {
  const list = peer.queued.splice(0);
  for (const cand of list) {
    try {
      await peer.pc.addIceCandidate(cand);
    } catch (e) {
      console.warn("a voice route candidate was refused:", e);
    }
  }
}

async function onSignal(c: Call, from: string, signal: VoiceSignal, retried = false): Promise<void> {
  // Only people the server says are in our channel get a connection.
  const v = useVoiceStates.getState().byUser[from];
  if (!v || v.channel_id !== c.channelId || from === c.meId) return;
  if (c.native) {
    if (signal.kind === "offer") c.nativePeers.add(from);
    try {
      await api.nativeVoiceSignal(from, signal);
    } catch (e) {
      console.warn("a voice setup message couldn't be used:", e);
      useVoice.getState().setPeer(from, "failed");
    }
    return;
  }
  let peer = c.peers.get(from);
  try {
    if (signal.kind === "offer") {
      if (peer && (peer.initiator || peer.pc.connectionState === "closed")) {
        closePeer(c, from);
        peer = undefined;
      }
      peer ??= makePeer(c, from, false);
      await peer.pc.setRemoteDescription({ type: "offer", sdp: signal.sdp });
      peer.remoteSet = true;
      await peer.pc.setLocalDescription();
      send(c.channelId, from, { kind: "answer", sdp: peer.pc.localDescription!.sdp });
      await flushCandidates(peer);
    } else if (signal.kind === "answer") {
      if (!peer) return;
      await peer.pc.setRemoteDescription({ type: "answer", sdp: signal.sdp });
      peer.remoteSet = true;
      await flushCandidates(peer);
    } else if (signal.kind === "candidate" && signal.candidate) {
      if (!peer) {
        // The offer hasn't arrived yet (messages can overtake each other): keep it for then.
        return;
      }
      if (peer.remoteSet) await peer.pc.addIceCandidate(signal.candidate);
      else peer.queued.push(signal.candidate);
    }
  } catch (e) {
    if (!retried && signal.kind === "offer") {
      // A stale connection from before they rejoined: start fresh once.
      closePeer(c, from);
      return onSignal(c, from, signal, true);
    }
    console.warn("a voice setup message couldn't be used:", e);
    useVoice.getState().setPeer(from, "failed");
  }
}

// ── Public API ──────────────────────────────────────────────────────────

export async function joinVoice(channelId: string, guildId: string, meId: string): Promise<void> {
  if (joining) return;
  await detectVoiceBackend();
  const support = voiceSupport();
  if (support.problem) throw new VoiceError(support.problem);
  joining = true;
  const vs = useVoice.getState();
  try {
    if (call) await leaveVoice();
    vs.set({ status: "joining", channelId, guildId });
    if (support.native) {
      await joinNative(channelId, guildId, meId);
      return;
    }
    // The microphone first: if it can't be had, nobody sees us arrive.
    const mic = await openMic();
    const ctx = new AudioContext();
    const c: Call = { channelId, guildId, meId, ice: [], mic, ctx, native: false, stopNative: null, nativePeers: new Set(), peers: new Map(), early: [], stopLocalVad: () => {} };
    call = c;
    let joined;
    try {
      joined = await api.voiceJoin(channelId, false, false);
    } catch (e) {
      endCall(c);
      throw new VoiceError(e instanceof IpcError ? e.message : String(e));
    }
    c.ice = joined.ice_servers;
    useVoiceStates.getState().apply(joined.state);
    joined.participants.forEach((p) => useVoiceStates.getState().apply(p));
    applyMicState();
    c.stopLocalVad = watchLevel(ctx, mic, (on) => {
      const v = me();
      const open = Boolean(v && !v.self_mute && !v.self_deafen && !v.server_mute && v.can_speak);
      useVoice.getState().setSpeaking(meId, on && open);
    });
    // We're the newest: call everyone already here.
    for (const p of joined.participants) if (p.user_id !== meId) makePeer(c, p.user_id, true);
    const early = c.early ?? [];
    c.early = null;
    for (const m of early) void onSignal(c, m.from, m.signal);
    useVoice.getState().set({ status: "connected" });
  } catch (e) {
    useVoice.getState().resetCall();
    throw e;
  } finally {
    joining = false;
  }
}

/** Join with ECHO's own engine making the calls. */
async function joinNative(channelId: string, guildId: string, meId: string): Promise<void> {
  const c: Call = { channelId, guildId, meId, ice: [], mic: null, ctx: null, native: true, stopNative: null, nativePeers: new Set(), peers: new Map(), early: [], stopLocalVad: () => {} };
  call = c;
  // The engine needs the routing servers, which come with joining. So we join first,
  // and if the microphone or speakers then can't be opened, we leave again.
  let joined;
  try {
    joined = await api.voiceJoin(channelId, false, false);
  } catch (e) {
    endCall(c);
    throw new VoiceError(e instanceof IpcError ? e.message : String(e));
  }
  c.ice = joined.ice_servers;
  useVoiceStates.getState().apply(joined.state);
  joined.participants.forEach((p) => useVoiceStates.getState().apply(p));
  const unlisten = await onNativeVoice((e) => onNativeEvent(c, e));
  c.stopNative = unlisten;
  try {
    await startNative(c);
  } catch (e) {
    endCall(c);
    await api.voiceLeave().catch((err) => console.warn("couldn't leave the channel after the audio failed:", err));
    throw new VoiceError(e instanceof IpcError ? e.message : String(e));
  }
  // We're the newest: call everyone already here.
  for (const p of joined.participants) {
    if (p.user_id === meId) continue;
    c.nativePeers.add(p.user_id);
    api.nativeVoiceCall(p.user_id).catch((e) => {
      console.warn("couldn't call someone in the channel:", e);
      useVoice.getState().setPeer(p.user_id, "failed");
    });
  }
  const early = c.early ?? [];
  c.early = null;
  for (const m of early) void onSignal(c, m.from, m.signal);
  useVoice.getState().set({ status: "connected" });
}

async function startNative(c: Call): Promise<void> {
  const s = useVoice.getState().settings;
  const v = me();
  const open = v ? !v.self_mute && !v.self_deafen && !v.server_mute && !v.server_deafen && v.can_speak : true;
  const run = (input: string, output: string) =>
    api.nativeVoiceStart({ ice: c.ice, input_device: input, output_device: output, config: { mic_open: open, sensitivity: s.sensitivity, peers: {} } });
  try {
    await run(s.inputDeviceId, s.outputDeviceId);
  } catch (e) {
    // A remembered device that has been unplugged: say so, and fall back to the default.
    if (e instanceof IpcError && e.code === "input_not_found" && s.inputDeviceId) {
      toast.error("The microphone you picked isn't connected, so ECHO is using the default one.");
      useVoice.getState().configure({ inputDeviceId: "" });
      return startNative(c);
    }
    if (e instanceof IpcError && e.code === "output_not_found" && s.outputDeviceId) {
      toast.error("The speakers you picked aren't connected, so ECHO is using the default ones.");
      useVoice.getState().configure({ outputDeviceId: "" });
      return startNative(c);
    }
    throw e;
  }
  pushNative();
}

function onNativeEvent(c: Call, e: NativeVoiceEvent) {
  if (call !== c) return;
  switch (e.type) {
    case "signal":
      send(c.channelId, e.to, e.signal);
      break;
    case "peer":
      useVoice.getState().setPeer(e.user_id, e.state);
      break;
    case "speaking":
      useVoice.getState().setSpeaking(e.user_id === "me" ? c.meId : e.user_id, e.on);
      break;
    case "failure":
      toast.error(`${e.message} You've left the voice channel; join it again once that's sorted.`);
      void leaveVoice();
      break;
  }
}

function endCall(c: Call) {
  for (const id of [...c.peers.keys()]) closePeer(c, id);
  c.stopLocalVad();
  c.mic?.getTracks().forEach((t) => t.stop());
  c.ctx?.close().catch(() => {});
  if (c.native) {
    c.stopNative?.();
    c.nativePeers.clear();
    api.nativeVoiceStop().catch((e) => console.warn("couldn't stop the native voice engine:", e));
  }
  if (call === c) call = null;
  useVoice.getState().resetCall();
}

/** Forget the call without telling the server (signed out: it learns on its own). */
export function dropCall() {
  if (call) endCall(call);
}

/** Leave the channel, here and on the server. */
export async function leaveVoice(): Promise<void> {
  const c = call;
  if (!c) return;
  endCall(c);
  try {
    await api.voiceLeave();
  } catch (e) {
    toast.error(`Couldn't tell the server you left, so you may still show as in the channel for a moment. ${e instanceof IpcError ? e.message : e}`);
  }
}

export async function setSelfMute(mute: boolean): Promise<void> {
  const v = me();
  if (!call || !v) return;
  // Unmuting while deafened also undeafens: you can't speak without hearing.
  const req = mute ? { self_mute: true } : { self_mute: false, self_deafen: false };
  await update(req);
}

export async function setSelfDeafen(deafen: boolean): Promise<void> {
  const v = me();
  if (!call || !v) return;
  // Undeafening gives the microphone back.
  await update(deafen ? { self_deafen: true } : { self_deafen: false, self_mute: v.self_mute && !v.self_deafen });
}

async function update(req: { self_mute?: boolean; self_deafen?: boolean }) {
  try {
    const st = await api.voiceUpdate(req);
    useVoiceStates.getState().apply(st);
    applyMicState();
    applyVolumes();
  } catch (e) {
    toast.error(e instanceof IpcError ? e.message : String(e));
  }
}

/** A gateway voice event arrived (already stored). Keep the connections in line with it. */
export function onVoiceState(v: VoiceState) {
  const c = call;
  if (!c) return;
  if (v.user_id === c.meId) {
    if (v.channel_id !== c.channelId && !joining) {
      endCall(c);
      toast.info(v.channel_id ? "You were moved to another voice channel." : "You were disconnected from the voice channel.");
      return;
    }
    applyMicState();
    applyVolumes();
    return;
  }
  if (v.channel_id !== c.channelId) closePeer(c, v.user_id);
  else if (c.native) pushNative();
  else {
    const p = c.peers.get(v.user_id);
    if (p) applyRemote(p);
  }
}

export function onVoiceSignal(channelId: string, from: string, signal: VoiceSignal) {
  const c = call;
  if (!c || c.channelId !== channelId) return;
  if (c.early) c.early.push({ from, signal });
  else void onSignal(c, from, signal);
}

/** The whole picture was replaced (reconnected without resuming): are we still in? */
export function onVoiceReplaced() {
  const c = call;
  if (!c || joining) return;
  if (me()?.channel_id !== c.channelId) {
    endCall(c);
    toast.error("Voice was disconnected, probably because the connection to the server dropped. Join the channel again.");
  }
}

// ── Devices ─────────────────────────────────────────────────────────────

export interface Device {
  deviceId: string;
  label: string;
}

export interface Devices {
  inputs: Device[];
  outputs: Device[];
  /** Names stay hidden until a microphone has been allowed once. */
  named: boolean;
}

export async function listDevices(): Promise<Devices> {
  await detectVoiceBackend();
  if (voiceSupport().native) {
    const d = await api.nativeVoiceDevices();
    const map = (x: { id: string; name: string }): Device => ({ deviceId: x.id, label: x.name });
    return { inputs: d.inputs.map(map), outputs: d.outputs.map(map), named: true };
  }
  const all = await navigator.mediaDevices.enumerateDevices();
  const inputs = all.filter((d) => d.kind === "audioinput");
  return { inputs, outputs: all.filter((d) => d.kind === "audiooutput"), named: inputs.some((d) => d.label) };
}

/** Switch microphones in the middle of a call. */
export async function changeInput(deviceId: string): Promise<void> {
  const c = call;
  if (c?.native) {
    await api.nativeVoiceSetDevice(true, deviceId).catch((e) => {
      throw new VoiceError(e instanceof IpcError ? e.message : String(e));
    });
    useVoice.getState().configure({ inputDeviceId: deviceId });
    return;
  }
  useVoice.getState().configure({ inputDeviceId: deviceId });
  if (!c || !c.mic || !c.ctx) return;
  const fresh = await openMic();
  const track = fresh.getAudioTracks()[0];
  for (const p of c.peers.values()) {
    const sender = p.pc.getSenders().find((s) => s.track?.kind === "audio");
    await sender?.replaceTrack(track);
  }
  c.stopLocalVad();
  c.mic.getTracks().forEach((t) => t.stop());
  c.mic = fresh;
  applyMicState();
  c.stopLocalVad = watchLevel(c.ctx, fresh, (on) => useVoice.getState().setSpeaking(c.meId, on && Boolean(fresh.getAudioTracks()[0]?.enabled)));
}

export async function changeOutput(deviceId: string): Promise<void> {
  if (call?.native) {
    await api.nativeVoiceSetDevice(false, deviceId).catch((e) => {
      throw new VoiceError(e instanceof IpcError ? e.message : String(e));
    });
    useVoice.getState().configure({ outputDeviceId: deviceId });
    return;
  }
  useVoice.getState().configure({ outputDeviceId: deviceId });
  for (const p of call?.peers.values() ?? []) {
    await (p.audio as HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> }).setSinkId?.(deviceId);
  }
}

/** Is a call going on right now? */
export function inCall(): boolean {
  return call !== null;
}
