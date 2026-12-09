/**
 * Bot command parsing and display rules shared by the Bot form and Bot views.
 * Commands stay argv arrays; this module only derives labels, models, effort, and templates.
 */
import type { AgentDto, BotSummary } from "../../ipc/types";
import { parseCommandArgv } from "../../presentation";

export interface EffortSpec {
  label: string;
  kind: "flag" | "config";
  flag: string;
  configKey?: string;
  aliases: readonly string[];
  fallbackFlags?: readonly string[];
  levels: readonly string[];
  stripLevelSuffix?: boolean;
}

export const EFFORT_LABELS: Record<string, string> = {
  none: "None",
  off: "Off",
  minimal: "Minimal",
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
  ultra: "Ultra",
  auto: "Auto",
};

const EFFORT_SPECS: Record<string, EffortSpec> = {
  claude: {
    label: "Reasoning effort",
    kind: "flag",
    flag: "--effort",
    aliases: ["--effort"],
    levels: ["low", "medium", "high", "xhigh", "max"],
  },
  codex: {
    label: "Reasoning effort",
    kind: "config",
    flag: "-c",
    configKey: "model_reasoning_effort",
    aliases: ["-c", "--config"],
    fallbackFlags: ["--reasoning-effort"],
    levels: ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"],
  },
  agy: {
    label: "Reasoning effort",
    kind: "flag",
    flag: "--effort",
    aliases: ["--effort", "-effort"],
    levels: ["none", "low", "medium", "high", "xhigh", "max"],
    stripLevelSuffix: true,
  },
  pi: {
    label: "Thinking level",
    kind: "flag",
    flag: "--thinking",
    aliases: ["--thinking"],
    levels: ["off", "minimal", "low", "medium", "high", "xhigh"],
  },
  omp: {
    label: "Thinking level",
    kind: "flag",
    flag: "--thinking",
    aliases: ["--thinking"],
    levels: ["off", "minimal", "low", "medium", "high", "xhigh", "max", "auto"],
  },
};

const AGY_LEVEL_SUFFIX = /^(.+)-(none|minimal|low|medium|high|xhigh|max)$/;

function binBase(command: string[] | string) {
  const argv = Array.isArray(command) ? command : command.trim().split(/\s+/);
  const raw = String(argv[0] || "").split(/[\\/]/).pop()?.replace(/\.exe$/i, "").toLowerCase() || "";
  return raw === "pi-real" ? "pi" : raw;
}

export function effortSpecFor(agentIdOrArgv: string | string[] | null | undefined): EffortSpec | null {
  const key = Array.isArray(agentIdOrArgv) ? binBase(agentIdOrArgv) : String(agentIdOrArgv || "").replace(/^template:/, "");
  return EFFORT_SPECS[key] ?? null;
}

function unquoteConfigValue(raw: string): string {
  const trimmed = raw.trim();
  if ((trimmed.startsWith('"') && trimmed.endsWith('"')) || (trimmed.startsWith("'") && trimmed.endsWith("'"))) {
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

function configKeyMatch(raw: string, key: string): string | null {
  const sep = raw.indexOf("=");
  if (sep === -1 || raw.slice(0, sep).trim() !== key) return null;
  return unquoteConfigValue(raw.slice(sep + 1));
}

export function stripModelFlag(argv: string[] = []) {
  const out: string[] = [];
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!;
    if (arg === "--model" || arg === "-m") { index += 1; continue; }
    if (arg.startsWith("--model=")) continue;
    out.push(arg);
  }
  return out;
}

export function stripEffortFlag(argv: string[] = [], agentId?: string | null) {
  const spec = effortSpecFor(agentId || argv);
  if (!spec) return [...argv];
  const out: string[] = [];
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]!;
    if (spec.kind === "flag") {
      if (spec.aliases.includes(arg)) { index += 1; continue; }
      if (spec.aliases.some((alias) => arg.startsWith(`${alias}=`))) continue;
    } else if (spec.configKey) {
      if (spec.aliases.includes(arg) && index + 1 < argv.length && configKeyMatch(argv[index + 1]!, spec.configKey) !== null) {
        index += 1; continue;
      }
      if (spec.aliases.some((alias) => arg.startsWith(`${alias}=`) && configKeyMatch(arg.slice(alias.length + 1), spec.configKey!) !== null)) {
        continue;
      }
      if (spec.fallbackFlags?.includes(arg)) { index += 1; continue; }
      if (spec.fallbackFlags?.some((flag) => arg.startsWith(`${flag}=`))) continue;
    }
    out.push(arg);
  }
  return out;
}

function extractEffort(argv: string[], spec: EffortSpec | null): string {
  if (!spec) return "";
  for (let index = 1; index < argv.length; index += 1) {
    const arg = argv[index]!;
    if (spec.kind === "flag") {
      if (spec.aliases.includes(arg) && argv[index + 1]) return argv[index + 1]!;
      const eq = spec.aliases.find((alias) => arg.startsWith(`${alias}=`));
      if (eq) return arg.slice(eq.length + 1);
    } else if (spec.configKey) {
      if (spec.aliases.includes(arg) && argv[index + 1]) {
        const value = configKeyMatch(argv[index + 1]!, spec.configKey);
        if (value !== null) return value;
      }
      for (const alias of spec.aliases) {
        if (arg.startsWith(`${alias}=`)) {
          const value = configKeyMatch(arg.slice(alias.length + 1), spec.configKey);
          if (value !== null) return value;
        }
      }
      if (spec.fallbackFlags?.includes(arg) && argv[index + 1]) return argv[index + 1]!;
      const eq = spec.fallbackFlags?.find((flag) => arg.startsWith(`${flag}=`));
      if (eq) return arg.slice(eq.length + 1);
    }
  }
  return "";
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
  const effort = extractEffort(argv, effortSpecFor(agent?.id || argv));
  return { agentId: agent?.id || null, model, effort, argv };
}

export function buildBotCommand(
  agent: AgentDto | undefined,
  model: string,
  effort = "",
  fallbackArgv: string[] = [],
) {
  const spec = effortSpecFor(agent?.id || fallbackArgv);
  const source = fallbackArgv.length
    ? fallbackArgv
    : agent?.baseCommand.length
      ? [...agent.baseCommand]
      : agent?.command.length
        ? agent.command
        : [];
  const base = stripEffortFlag(stripModelFlag(source), agent?.id);
  const trimmedEffort = effort.trim();
  let trimmedModel = model.trim();
  if (spec?.stripLevelSuffix && trimmedEffort && trimmedModel) {
    const match = AGY_LEVEL_SUFFIX.exec(trimmedModel);
    if (match && match[2] !== trimmedEffort) trimmedModel = match[1]!;
  }
  if (trimmedModel) base.push("--model", trimmedModel);
  if (spec && trimmedEffort) {
    if (spec.kind === "config" && spec.configKey) base.push(spec.flag, `${spec.configKey}=${trimmedEffort}`);
    else base.push(spec.flag, trimmedEffort);
  }
  return base;
}

export function summarizeBot(bot: Pick<BotSummary, "command"> | null | undefined, agents: AgentDto[] = []) {
  const parsed = parseBotCommand(bot?.command, agents);
  const agent = agents.find((item) => item.id === parsed.agentId);
  const agentName = agent?.name || binBase(parsed.argv) || "custom";
  return [agentName, parsed.model, parsed.effort].filter(Boolean).join(" · ");
}

export function templateNameFor(agent: AgentDto | null | undefined, argv: string[] = []) {
  if (agent?.templateName) return agent.templateName;
  if (agent?.id && !agent.id.startsWith("template:")) return agent.id;
  const raw = String(argv[0] || "").split(/[\\/]/).pop()?.replace(/\.exe$/i, "") || "";
  return raw.replace(/[^A-Za-z0-9._-]/g, "-").replace(/^-+|-+$/g, "") || "custom-agent";
}
