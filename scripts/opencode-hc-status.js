// OpenCode OSC 7501 status plugin for Tearoom over embedded herdr-core (hc).
// Install into ~/.config/opencode/plugins/tearoom-hc-status.js.
// Emits OSC 7501 only when running inside an hc terminal (HC_TERMINAL_ID set).

const active = () => Boolean(process.env.HC_TERMINAL_ID);

const b64 = (text) => Buffer.from(String(text).slice(0, 80), "utf8").toString("base64");

function emit(state, opts = {}) {
  if (!active()) return;
  const parts = [`state=${state}`, "app=opencode"];
  if (opts.kind) parts.push(`kind=${opts.kind}`);
  if (opts.msg) parts.push(`msg=${b64(opts.msg)}`);
  process.stdout.write(`\x1b]7501;${parts.join(":")}\x1b\\`);
}

function mapStatus(raw) {
  const value = String(typeof raw === "string" ? raw : raw?.type ?? "").toLowerCase();
  if (value === "idle") return "idle";
  if (["busy", "active", "running", "working", "pending", "retry", "streaming"].includes(value)) {
    return "working";
  }
  return null;
}

export default async function TearoomHcStatusPlugin() {
  if (!active()) return {};
  emit("idle");
  return {
    event: async ({ event }) => {
      const kind = event?.type;
      if (kind === "session.status") {
        const mapped = mapStatus(event?.properties?.status);
        if (mapped) emit(mapped);
      } else if (kind === "session.idle") {
        emit("idle");
      } else if (kind === "session.error") {
        emit("error", { msg: event?.properties?.error?.message ?? "session error" });
      } else if (kind === "permission.asked") {
        emit("blocked", { kind: "permission", msg: event?.properties?.permission ?? "permission" });
      } else if (kind === "question.asked") {
        emit("blocked", { kind: "question", msg: "waiting for answer" });
      } else if (kind === "permission.replied" || kind === "question.replied") {
        emit("working");
      }
    },
  };
}
