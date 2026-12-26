import type { OpenedNote, ShellStatus } from "./shell";

export type StreamEntry =
  | { id: string; at: string; role: "user"; text: string }
  | { id: string; at: string; role: "ultron"; kind: "message"; tone: "info" | "success" | "error"; title: string; text: string }
  | { id: string; at: string; role: "ultron"; kind: "status"; status: ShellStatus }
  | { id: string; at: string; role: "ultron"; kind: "note"; note: OpenedNote }
  | {
      id: string;
      at: string;
      role: "ultron";
      kind: "reply";
      text: string;
      provider?: string;
      model?: string;
      stopped?: boolean;
      error?: string;
    };

export function suggestedTranscriptName(date = new Date()): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return `ultron-session-${year}-${month}-${day}-${hours}${minutes}.md`;
}

function describeEntry(entry: StreamEntry): string {
  if (entry.role === "user") {
    return `## You · ${entry.at}\n\n\`\`\`text\n${entry.text}\n\`\`\``;
  }
  switch (entry.kind) {
    case "message":
      return `## Ultron · ${entry.at} — ${entry.title}\n\n${entry.text}`;
    case "status": {
      const status = entry.status;
      return [
        `## Ultron · ${entry.at} — Runtime check`,
        "",
        "| Field | Value |",
        "| --- | --- |",
        `| App | ${status.appName} ${status.appVersion} |`,
        `| Tauri | ${status.tauriVersion} |`,
        `| System | ${status.osName} (${status.os}) |`,
        `| Architecture | ${status.arch} |`,
        `| Host | ${status.hostname} |`,
        `| Logical CPUs | ${status.logicalCpus} |`,
        `| Process | ${status.pid} |`,
      ].join("\n");
    }
    case "note":
      return [
        `## Ultron · ${entry.at} — Note opened`,
        "",
        `**${entry.note.name}** · ${entry.note.extension.toUpperCase()} · ${entry.note.sizeBytes} bytes`,
        "",
        "```text",
        entry.note.content.trimEnd(),
        "```",
      ].join("\n");
    case "reply": {
      const origin = [entry.provider, entry.model].filter(Boolean).join(" · ");
      const lines = [`## Ultron · ${entry.at}${origin ? ` — ${origin}` : ""}`];
      if (entry.stopped) {
        lines.push("", "_Stopped by the user._");
      }
      if (entry.error) {
        lines.push("", `> Error: ${entry.error}`);
      }
      lines.push("", entry.text.trim() ? entry.text.trimEnd() : "_No reply text._");
      return lines.join("\n");
    }
  }
}

export function buildTranscript(
  entries: StreamEntry[],
  options: { exportedAt?: Date; appVersion?: string } = {},
): string {
  const exportedAt = options.exportedAt ?? new Date();
  const version = options.appVersion ?? __APP_VERSION__;
  const lines = [
    "# Ultron session",
    "",
    `- Exported: ${exportedAt.toISOString()}`,
    `- App: Ultron ${version} (Phase 2 local assistant core)`,
    `- Turns: ${entries.length}`,
    "",
  ];
  if (entries.length === 0) {
    lines.push("_This session was empty when exported._", "");
  } else {
    for (const entry of entries) {
      lines.push(describeEntry(entry), "");
    }
  }
  lines.push("---", "Exported locally by Ultron.", "");
  return lines.join("\n");
}
