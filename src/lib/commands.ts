export type ComposerAction =
  | { kind: "status" }
  | { kind: "open" }
  | { kind: "save" }
  | { kind: "theme" }
  | { kind: "providers" }
  | { kind: "about" }
  | { kind: "help" }
  | { kind: "clear" }
  | { kind: "unknown"; name: string }
  | { kind: "freeText"; text: string };

export interface ShellCommandHelp {
  command: string;
  label: string;
  description: string;
  shortcut?: string;
}

export const SHELL_COMMANDS: ShellCommandHelp[] = [
  {
    command: "/status",
    label: "Check runtime",
    description: "Read real host, OS, CPU and bridge facts from Rust.",
  },
  {
    command: "/open",
    label: "Open a local note",
    description: "Pick a txt, md, json, log, csv or yaml note through the native dialog.",
    shortcut: "Ctrl/⌘ O",
  },
  {
    command: "/save",
    label: "Save transcript",
    description: "Write this session to a Markdown file through the native dialog.",
    shortcut: "Ctrl/⌘ S",
  },
  {
    command: "/theme",
    label: "Toggle appearance",
    description: "Switch between Ember (dark) and Daylight (light).",
    shortcut: "Ctrl/⌘ ⇧ D",
  },
  {
    command: "/providers",
    label: "Model providers",
    description: "Add an Ollama or OpenAI-compatible provider and choose the active model.",
  },
  {
    command: "/help",
    label: "Shell commands",
    description: "List every command this shell understands.",
  },
  {
    command: "/about",
    label: "About Ultron",
    description: "Show version, bridge details and what is in this build.",
  },
  {
    command: "/clear",
    label: "Clear session stream",
    description: "Start a fresh session. This does not delete saved files.",
    shortcut: "Ctrl/⌘ N",
  },
];

export function parseComposerInput(raw: string): ComposerAction {
  const text = raw.trim();
  if (!text) {
    return { kind: "freeText", text: "" };
  }
  if (!text.startsWith("/")) {
    return { kind: "freeText", text };
  }
  const name = text.split(/\s+/, 1)[0].toLowerCase();
  switch (name) {
    case "/status":
      return { kind: "status" };
    case "/open":
      return { kind: "open" };
    case "/save":
      return { kind: "save" };
    case "/theme":
      return { kind: "theme" };
    case "/providers":
      return { kind: "providers" };
    case "/about":
      return { kind: "about" };
    case "/help":
      return { kind: "help" };
    case "/clear":
      return { kind: "clear" };
    default:
      return { kind: "unknown", name };
  }
}

export function filterShellCommands(query: string): ShellCommandHelp[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return SHELL_COMMANDS;
  }
  return SHELL_COMMANDS.filter((item) =>
    `${item.command} ${item.label} ${item.description}`.toLowerCase().includes(needle),
  );
}
