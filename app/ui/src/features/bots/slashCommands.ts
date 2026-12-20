/**
 * Deterministic Bot Direct Chat slash commands (/model, /compact, /new).
 * Only actions with predictable Tearoom/hc semantics live here; interactive TUI
 * menus stay in the Terminal Drawer.
 */
import { transport } from "../../ipc/transport";
import type { AgentDto, BotSession, BotSummary } from "../../ipc/types";
import { botSupportsCompact, isTemplateCommand, parseBotCommand, withModelArg } from "./botCommands";

export type SlashCommandName = "model" | "compact" | "new";
export interface SlashCommandDef {
  name: SlashCommandName;
  usage: string;
  description: string;
  disabledReason?: string;
}

export function availableSlashCommands({ bot, agents, session }: {
  bot: BotSummary; agents: AgentDto[]; session?: BotSession | null;
}): SlashCommandDef[] {
  const supportsCompact = botSupportsCompact(bot, agents);
  const status = typeof session?.status === "string" ? session.status : session?.status?.state || "";
  const compactReason = !supportsCompact
    ? "Not supported for this CLI (use /new or Terminal)"
    : !session?.live
      ? "Session is not running"
      : status === "working" || status === "blocked"
        ? `Session is ${status}`
        : undefined;
  return [
    { name: "model", usage: transport.supports("bot_update") ? "/model [name]" : "/model", description: transport.supports("bot_update") ? "Show or switch Bot model (restarts session)" : "Show Bot model" },
    { name: "compact", usage: "/compact [note]", description: "Compact live session context via hc", disabledReason: compactReason },
    { name: "new", usage: "/new", description: "Start a fresh Bot session" },
  ];
}

export function parseSlashCommand(text: string): { name: SlashCommandName; arg: string } | null {
  const match = text.trim().match(/^\/(model|compact|new)(?:\s+([\s\S]*))?$/i);
  if (!match) return null;
  return { name: match[1]!.toLowerCase() as SlashCommandName, arg: (match[2] || "").trim() };
}

export async function executeSlashCommand({
  text, bot, threadId, agents, session, onNewSession, onFeedback, onRefresh,
}: {
  text: string; bot: BotSummary; threadId: string; agents: AgentDto[]; session?: BotSession | null;
  onNewSession: () => Promise<void>; onFeedback: (message: string) => void;
  onRefresh?: () => Promise<unknown> | unknown;
}): Promise<boolean> {
  const parsed = parseSlashCommand(text);
  if (!parsed) return false;
  if (parsed.name === "new") {
    await onNewSession();
    return true;
  }
  if (parsed.name === "compact") {
    await transport.projectCompact({ project: threadId, bot: bot.id, text: parsed.arg || undefined });
    onFeedback(`Sent /compact to @${bot.name}`);
    await onRefresh?.();
    return true;
  }
  if (!parsed.arg || !transport.supports("bot_update")) {
    const configured = parseBotCommand(bot.command, agents).model;
    const parts = [
      configured ? `Configured model: ${configured}` : "Model: CLI default",
      transport.supports("bot_update") ? "Use /model <name> to switch." : "Change the model on the desktop.",
    ];
    onFeedback(parts.join(" · "));
    return true;
  }
  if (isTemplateCommand(bot, agents)) {
    onFeedback("This Bot uses an hc template; edit its model in Bot Settings.");
    return true;
  }
  const command = withModelArg(bot.command, parsed.arg);
  await transport.botUpdate({ bot: bot.id, command });
  if (session?.live) {
    await transport.projectRestart({ project: threadId, bot: bot.id, confirm: true });
    onFeedback(`Switched model to ${parsed.arg} and restarted @${bot.name}`);
  } else {
    onFeedback(`Switched model to ${parsed.arg}`);
  }
  await onRefresh?.();
  return true;
}
