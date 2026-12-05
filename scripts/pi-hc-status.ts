// Reports Pi's lifecycle and current tool call to hc over OSC 7501; task
// results remain Task Records. Words are colon-separated; `msg` is base64,
// as hc's status protocol requires. Pi exposes no permission or question
// event, so `kind` is never reported.
export default function (pi: any) {
  const report = (state: string, msg?: string) => {
    const words = [`state=${state}`];
    if (msg) words.push(`msg=${Buffer.from(msg, "utf8").toString("base64")}`);
    process.stdout.write(`\u001b]7501;${words.join(":")}\u0007`);
  };
  // The tool call becomes a short one-line label: control characters and
  // newlines are dropped and the text is bounded before it reaches a panel.
  const preview = (args: any) => {
    let raw = "";
    if (typeof args?.command === "string") raw = args.command;
    else if (typeof args?.path === "string") raw = args.path;
    else {
      try {
        raw = JSON.stringify(args) ?? "";
      } catch {
        raw = "";
      }
    }
    return raw.replace(/[\u0000-\u001f\u007f]/g, " ").trim().slice(0, 64);
  };
  pi.on("session_start", () => report("idle"));
  pi.on("agent_start", () => report("working"));
  pi.on("tool_execution_start", (event: any) => {
    const msg = [event.toolName, preview(event.args)].filter(Boolean).join(": ");
    if (msg) report("working", msg.slice(0, 80));
  });
  // A finished turn returns to Pi's ready input box. hc can guard the next
  // send atomically on idle, while still observing the working-to-idle edge.
  pi.on("agent_end", () => report("idle"));
  pi.on("agent_error", () => report("error"));
}
