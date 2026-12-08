// Reports Pi's lifecycle and current tool call to hc over OSC 7501; task
// results remain Task Records. Words are colon-separated; `msg` is base64,
// as hc's status protocol requires. Pi exposes no permission or question
// event, so `kind` is never reported.
export default function (pi: any) {
  let failure: string | undefined;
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
  const latestAssistant = (event: any) =>
    [...(Array.isArray(event?.messages) ? event.messages : [])]
      .reverse()
      .find((item: any) => item?.role === "assistant");
  const errorMessage = (event: any) => {
    const message = latestAssistant(event);
    return typeof message?.errorMessage === "string" ? message.errorMessage : "agent turn failed";
  };
  pi.on("session_start", () => {
    failure = undefined;
    report("idle");
  });
  pi.on("agent_start", () => {
    failure = undefined;
    report("working");
  });
  pi.on("tool_execution_start", (event: any) => {
    const msg = [event.toolName, preview(event.args)].filter(Boolean).join(": ");
    if (msg) report("working", msg.slice(0, 80));
  });
  // A finished turn returns to Pi's ready input box. hc can guard the next
  // send atomically on idle, while still observing the working-to-idle edge.
  // Pi can end an attempt before its automatic retry. Keep the terminal
  // working/error until the retry starts or the whole run settles; otherwise
  // hc may classify a rate-limit failure as a clean empty Worker.
  pi.on("agent_end", (event: any) => {
    failure = latestAssistant(event)?.stopReason === "error" ? errorMessage(event) : undefined;
    report(failure ? "error" : "idle", failure);
  });
  pi.on("agent_settled", () => {
    if (!failure) {
      report("idle");
    } else if (process.env.TEAROOM_WORKER) {
      // Only this boundary confirms Pi has exhausted its own retries.
      const reason = failure.replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, 500);
      process.stderr.write(`\nPi Worker failed: ${reason}\n`, () => process.exit(1));
    }
  });
  pi.on("agent_error", (event: any) => {
    failure = errorMessage(event);
    report("error", failure);
  });
}
