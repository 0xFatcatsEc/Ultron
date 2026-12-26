import { describe, expect, it } from "vitest";
import { filterShellCommands, parseComposerInput, SHELL_COMMANDS } from "./commands";
import { parseDeepLink } from "./deeplink";
import { basename, excerpt, fileStem, formatBytes, formatModified } from "./format";

describe("parseComposerInput", () => {
  it("parses every known shell command, ignoring case and trailing arguments", () => {
    expect(parseComposerInput("/status")).toEqual({ kind: "status" });
    expect(parseComposerInput("  /OPEN extra ")).toEqual({ kind: "open" });
    expect(parseComposerInput("/save")).toEqual({ kind: "save" });
    expect(parseComposerInput("/theme")).toEqual({ kind: "theme" });
    expect(parseComposerInput("/about")).toEqual({ kind: "about" });
    expect(parseComposerInput("/help")).toEqual({ kind: "help" });
    expect(parseComposerInput("/clear")).toEqual({ kind: "clear" });
  });

  it("treats ordinary text as free text", () => {
    expect(parseComposerInput("  plan my week  ")).toEqual({
      kind: "freeText",
      text: "plan my week",
    });
  });

  it("returns empty free text for blank input", () => {
    expect(parseComposerInput("   ")).toEqual({ kind: "freeText", text: "" });
  });

  it("marks unknown slash commands with their lowercased name", () => {
    expect(parseComposerInput("/Deploy now")).toEqual({ kind: "unknown", name: "/deploy" });
  });
});

describe("filterShellCommands", () => {
  it("returns every command for an empty query", () => {
    expect(filterShellCommands("  ")).toHaveLength(SHELL_COMMANDS.length);
  });

  it("matches by label, description and command name case-insensitively", () => {
    expect(filterShellCommands("TRANSCRIPT").map((item) => item.command)).toContain("/save");
    expect(filterShellCommands("appearance").map((item) => item.command)).toEqual(["/theme"]);
    expect(filterShellCommands("/help").map((item) => item.command)).toEqual(["/help"]);
  });

  it("returns an empty list when nothing matches", () => {
    expect(filterShellCommands("zzzz-no-match")).toEqual([]);
  });
});

describe("parseDeepLink", () => {
  it("maps supported links to shell actions", () => {
    expect(parseDeepLink("ultron://status")).toMatchObject({ ok: true, action: { kind: "status" } });
    expect(parseDeepLink("ultron://open/")).toMatchObject({ ok: true, action: { kind: "open" } });
    expect(parseDeepLink("ultron://new")).toMatchObject({ ok: true, action: { kind: "clear" } });
    expect(parseDeepLink("ultron://help")).toMatchObject({ ok: true, action: { kind: "help" } });
  });

  it("rejects other schemes and unknown targets with guidance", () => {
    const wrongScheme = parseDeepLink("https://example.com/status");
    expect(wrongScheme).toMatchObject({ ok: false });
    if (!wrongScheme.ok) {
      expect(wrongScheme.reason).toContain("ultron://");
    }
    const unknown = parseDeepLink("ultron://deploy");
    expect(unknown).toMatchObject({ ok: false });
    if (!unknown.ok) {
      expect(unknown.reason).toContain("ultron://status");
    }
    expect(parseDeepLink("not a url")).toMatchObject({ ok: false });
  });
});

describe("format helpers", () => {
  it("formats byte sizes across unit boundaries", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2.0 KB");
    expect(formatBytes(150 * 1024)).toBe("150 KB");
    expect(formatBytes(2 * 1024 * 1024)).toBe("2.0 MB");
    expect(formatBytes(-5)).toBe("0 B");
  });

  it("extracts safe file stems and basenames", () => {
    expect(fileStem("Project Plan.md")).toBe("Project-Plan");
    expect(fileStem(".env")).toBe("note");
    expect(basename("/home/runner/notes/todo.md")).toBe("todo.md");
    expect(basename("C:\\Users\\ada\\todo.md")).toBe("todo.md");
  });

  it("excerpts long text at the requested length with an ellipsis", () => {
    const long = "word ".repeat(100);
    const result = excerpt(long, 40);
    expect(result.endsWith("…")).toBe(true);
    expect(result.length).toBeLessThanOrEqual(41);
    expect(excerpt("short", 40)).toBe("short");
  });

  it("reports unknown modification times instead of guessing", () => {
    expect(formatModified(null)).toBe("Unknown");
    expect(formatModified(Number.NaN)).toBe("Unknown");
    expect(formatModified(Date.UTC(2026, 0, 15))).not.toBe("Unknown");
  });
});
