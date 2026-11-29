// One copy action that hands a Room to an agent outside Tearoom: the pasted
// recipe joins the roster from the CLI, catches up on the history, and drives
// work with @mentions. Task Rooms carry their Store location; project Rooms
// carry the workspace directory. Desktop only — the LAN face has no clipboard
// contract.

const shellQuote = (value) => `'${String(value).replaceAll("'", `'\\''`)}'`;

export function initRoomLink(button, transport, { status }) {
  if (transport.kind !== "desktop") {
    button.remove();
    return { target() {} };
  }
  let target = null;
  const render = () => { button.hidden = !target; };
  button.addEventListener("click", async () => {
    if (!target) return;
    const room = shellQuote(target.id);
    const at = (line) => target.catalog
      ? `TEAROOM_TASK_HOME=${shellQuote(target.root)} tearoom --task-list ${line}`
      : `cd ${shellQuote(target.root)} && tearoom ${line}`;
    const recipe = [
      "# Read the Tearoom Room and inspect the available Roles:",
      `${at(`read --room ${room}`)}  # catch up on the history`,
      at("role list"),
      `# Reuse an existing Role or see ${at("role init --help")} before adding one.`,
      `# ${at(`room roles --room ${room} --add '<assistant-name>,<worker-role>'`)}`,
      `# ${at(`send --room ${room} --as '<assistant-name>' --to '@<worker-role>' --text '<assignment>'`)}`,
    ].join("\n");
    try {
      await navigator.clipboard.writeText(recipe);
      status("Room link copied — paste it to the assistant taking over this Room.");
    } catch (error) {
      status(`Copy failed: ${error}`);
    }
  });
  render();
  return {
    target(next) {
      target = next ? { ...next, catalog: Boolean(next.catalog) } : null;
      render();
    },
  };
}
