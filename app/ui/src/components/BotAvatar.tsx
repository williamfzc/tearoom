// Deterministic matte-pebble Bot avatar for the desktop renderer.
// Maps a Bot name to a soft ceramic tone, micro-expression, and staggered motion phase.
import { useId, type CSSProperties } from "react";

export type BotAvatarState = "idle" | "working" | "needs";

export interface PebblePalette {
  hi: string;
  mid: string;
  ink: string;
}

export interface BotAvatarSpec {
  palette: PebblePalette;
  faceIndex: number;
  dx: number;
  dy: number;
  tilt: number;
  phase: string;
}

const SOFT_PALETTES: readonly PebblePalette[] = [
  { hi: "#E8EDE4", mid: "#C9D6C2", ink: "#243022" }, // tea sage
  { hi: "#F2ECE4", mid: "#DFD3C3", ink: "#2E2720" }, // warm oat
  { hi: "#E5ECF2", mid: "#C4D3E0", ink: "#1F2A34" }, // mist blue
  { hi: "#F1E6E2", mid: "#DFC8C0", ink: "#33221E" }, // soft clay
  { hi: "#ECE7F1", mid: "#D3C8DF", ink: "#2A2233" }, // pale lavender
  { hi: "#4A4B50", mid: "#323338", ink: "#ECEAE4" }, // matte charcoal
  { hi: "#F0EFE9", mid: "#DCDAD2", ink: "#252527" }, // warm stone
  { hi: "#E4EFEF", mid: "#C1D8D8", ink: "#1D2E2E" }, // celadon
];

const NEEDS_PALETTE: PebblePalette = { hi: "#F5DFB0", mid: "#E2B55A", ink: "#3B2606" };
const FACE_COUNT = 8;

function hash32(input: string): number {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function botAvatarSpec(name: string | null | undefined, state: BotAvatarState = "idle"): BotAvatarSpec {
  const key = String(name || "bot").trim().toLowerCase() || "bot";
  const rand = mulberry32(hash32(key));
  const basePalette = SOFT_PALETTES[Math.floor(rand() * SOFT_PALETTES.length)]!;
  const palette = state === "needs" ? NEEDS_PALETTE : basePalette;
  const dx = Number(((rand() - 0.5) * 3.0).toFixed(1));
  const dy = Number(((rand() - 0.5) * 2.0).toFixed(1));
  const tilt = Math.round((rand() - 0.5) * 14);
  const phase = `-${(rand() * 4.5).toFixed(2)}s`;
  const faceIndex = Math.floor(rand() * FACE_COUNT);
  return { palette, faceIndex, dx, dy, tilt, phase };
}

function MicroFace({ index, sw, state }: { index: number; sw: number; state: BotAvatarState }) {
  if (state === "needs") {
    // Wide-awake attentive asking expression (• o •) so Needs-you reads clearly even at 18px.
    return <>
      <g className="bot-eyes-g"><circle cx={-4.6} cy={-1.6} r={2.05} fill="currentColor" /><circle cx={4.6} cy={-1.6} r={2.05} fill="currentColor" /></g>
      <circle cx={0} cy={3.2} r={1.85} fill="none" stroke="currentColor" strokeWidth={sw * 0.95} />
    </>;
  }
  switch (index) {
    case 0: // · ◡ ·
      return <>
        <g className="bot-eyes-g"><circle cx={-4.4} cy={-1.2} r={1.65} fill="currentColor" /><circle cx={4.4} cy={-1.2} r={1.65} fill="currentColor" /></g>
        <path d="M-2.2 2.2 Q0 4.2 2.2 2.2" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    case 1: // · _ ·
      return <>
        <g className="bot-eyes-g"><circle cx={-4.6} cy={-1.1} r={1.65} fill="currentColor" /><circle cx={4.6} cy={-1.1} r={1.65} fill="currentColor" /></g>
        <path d="M-2.2 2.6 H2.2" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    case 2: // · o ·
      return <>
        <g className="bot-eyes-g"><circle cx={-4.6} cy={-1.2} r={1.65} fill="currentColor" /><circle cx={4.6} cy={-1.2} r={1.65} fill="currentColor" /></g>
        <circle cx={0} cy={2.7} r={1.35} fill="none" stroke="currentColor" strokeWidth={sw * 0.85} />
      </>;
    case 3: // · — ◡ (wink)
      return <>
        <g className="bot-eyes-g"><circle cx={-4.4} cy={-1.2} r={1.65} fill="currentColor" /><path d="M2.6 -1.1 H6.2" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" /></g>
        <path d="M-2.0 2.3 Q0 4.0 2.0 2.3" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    case 4: // ◠ ◡ ◠
      return <>
        <g className="bot-eyes-g"><path d="M-6.4 -0.6 A2.0 2.0 0 0 1 -2.4 -0.6 M2.4 -0.6 A2.0 2.0 0 0 1 6.4 -0.6" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" /></g>
        <path d="M-1.9 2.4 Q0 4.0 1.9 2.4" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    case 5: // · へ ·
      return <>
        <g className="bot-eyes-g"><circle cx={-4.5} cy={-1.2} r={1.65} fill="currentColor" /><circle cx={4.5} cy={-1.2} r={1.65} fill="currentColor" /></g>
        <path d="M-2.0 3.2 Q0 1.5 2.0 3.2" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    case 6: // — _ —
      return <>
        <g className="bot-eyes-g"><path d="M-6.4 -1.1 H-2.6 M2.6 -1.1 H6.4" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" /></g>
        <path d="M-2.0 2.6 H2.0" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" />
      </>;
    default: // · v ·
      return <>
        <g className="bot-eyes-g"><circle cx={-4.5} cy={-1.2} r={1.65} fill="currentColor" /><circle cx={4.5} cy={-1.2} r={1.65} fill="currentColor" /></g>
        <path d="M-1.9 2.0 L0 3.7 L1.9 2.0" fill="none" stroke="currentColor" strokeWidth={sw} strokeLinecap="round" strokeLinejoin="round" />
      </>;
  }
}

export function BotAvatar({
  name, size = 18, state = "idle", className,
}: {
  name: string | null | undefined; size?: number; state?: BotAvatarState; className?: string;
}) {
  const gradId = `bot-pebble-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const spec = botAvatarSpec(name, state);
  const sw = size <= 20 ? 2.4 : 2.0;
  const stateClass = state === "working" ? "is-working" : state === "needs" ? "is-needs" : "";
  const classes = ["bot-avatar", stateClass, className].filter(Boolean).join(" ");
  const style = { color: spec.palette.ink, "--bot-phase": spec.phase } as CSSProperties;

  const isWorking = state === "working";
  const pebbleRadius = isWorking ? 11.6 : 14.2;
  const faceTransform = state === "needs"
    ? "translate(16 15.8)"
    : isWorking
      ? "translate(16 16)"
      : `translate(${16 + spec.dx} ${16 + spec.dy}) rotate(${spec.tilt})`;

  return (
    <svg className={classes} width={size} height={size} viewBox="0 0 32 32" style={style} aria-hidden="true">
      <defs>
        <radialGradient id={gradId} cx="35%" cy="28%" r="72%">
          <stop offset="0%" stopColor={spec.palette.hi} />
          <stop offset="100%" stopColor={spec.palette.mid} />
        </radialGradient>
      </defs>
      {isWorking && (
        <g className="bot-orbit-g">
          <circle cx={16} cy={16} r={14.8} fill="none" stroke="var(--ink, currentColor)" strokeWidth={size <= 20 ? 2.3 : 2.0}
            strokeLinecap="round" strokeDasharray="15 31.5" opacity={0.58} />
        </g>
      )}
      <g className="bot-pebble-g">
        <circle cx={16} cy={16} r={pebbleRadius} fill={`url(#${gradId})`} />
        <g transform={faceTransform}>
          <g className="bot-face-g">
            <MicroFace index={spec.faceIndex} sw={isWorking ? sw * 0.92 : sw} state={state} />
          </g>
        </g>
      </g>
    </svg>
  );
}

type TaskActorSource = {
  assignees?: string[];
  openAsks?: Array<{ author?: string }>;
  latestActivity?: { agent?: string | null } | null;
};

export function taskActorNames(
  task: TaskActorSource,
  bots: Array<{ id: string; name: string }> = [],
  state: BotAvatarState = "idle",
): string[] {
  const resolve = (id: string) => bots.find((b) => b.id === id)?.name || id;
  const seen = new Set<string>();
  const out: string[] = [];
  const push = (raw?: string | null) => {
    const clean = String(raw || "").trim().replace(/^@/, "");
    if (!clean || clean === "owner") return;
    const resolved = resolve(clean);
    const key = resolved.toLowerCase();
    if (seen.has(key)) return;
    seen.add(key);
    out.push(resolved);
  };
  if (state === "needs") push(task.openAsks?.[0]?.author);
  for (const id of task.assignees || []) push(id);
  if (out.length === 0 && state === "working") push(task.latestActivity?.agent);
  return out;
}

export function BotAvatarStack({
  names, size = 18, max = 3, state = "idle", workerCount, className,
}: {
  names: string[]; size?: number; max?: number; state?: BotAvatarState; workerCount?: number; className?: string;
}) {
  const visible = names.slice(0, max);
  const extra = names.length - visible.length;
  const showWorkers = workerCount != null && workerCount > 1;
  if (!visible.length && !showWorkers) return null;
  const titleParts = [
    ...names.map((n) => `@${n}`),
    ...(showWorkers ? [`${workerCount} workers`] : []),
  ];
  return (
    <span className={["bot-avatar-stack", className].filter(Boolean).join(" ")} title={titleParts.join(" · ")}>
      {visible.length > 0 && (
        <span className="bot-avatar-group">
          {visible.map((name) => <BotAvatar key={name} name={name} size={size} state={state} />)}
          {extra > 0 && <span className="bot-avatar-more">+{extra}</span>}
        </span>
      )}
      {showWorkers && <span className="worker-count-chip" aria-label={`${workerCount} workers`}>×{workerCount}</span>}
    </span>
  );
}
