/**
 * Bot command parsing and display rules shared by the Bot form and Bot views.
 * Commands stay raw argv arrays passed directly to herdr-core.
 */
import type { AgentDto, BotSummary } from "../../ipc/types";
import { parseCommandArgv } from "../../presentation";

function binBase(command: string[] | string) {
  const argv = Array.isArray(command) ? command : command.trim().split(/\s+/);
  const raw = String(argv[0] || "").split(/[\\/]/).pop()?.replace(/\.exe$/i, "").toLowerCase() || "";
  return raw === "pi-real" ? "pi" : raw;
}

export function parseBotCommand(command: string[] | string | null | undefined, agents: AgentDto[] = []) {
  let argv: string[] = [];
  try { argv = Array.isArray(command) ? command : parseCommandArgv(command || ""); } catch { argv = []; }
  const base = binBase(argv);
  const agent = agents.find((item) => item.id === base || item.id === `template:${base}` || Boolean(item.baseCommand.length && binBase(item.baseCommand) === base));
  let model = "";
  for (let index = 1; index < argv.length; index += 1) {
    if ((argv[index] === "--model" || argv[index] === "-m") && argv[index + 1]) { model = argv[index + 1]!; break; }
    if (argv[index]!.startsWith("--model=")) { model = argv[index]!.slice("--model=".length); break; }
  }
  return { agentId: agent?.id || null, model, argv };
}

export function summarizeBot(bot: Pick<BotSummary, "command"> | null | undefined, agents: AgentDto[] = []) {
  const parsed = parseBotCommand(bot?.command, agents);
  const agent = agents.find((item) => item.id === parsed.agentId);
  const agentName = agent?.name || binBase(parsed.argv) || "custom";
  return [agentName, parsed.model].filter(Boolean).join(" · ");
}

export function templateNameFor(agent: AgentDto | null | undefined, argv: string[] = []) {
  if (agent?.templateName) return agent.templateName;
  if (agent?.id && !agent.id.startsWith("template:")) return agent.id;
  const raw = String(argv[0] || "").split(/[\\/]/).pop()?.replace(/\.exe$/i, "") || "";
  return raw.replace(/[^A-Za-z0-9._-]/g, "-").replace(/^-+|-+$/g, "") || "custom-agent";
}
