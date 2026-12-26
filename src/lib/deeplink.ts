import type { ComposerAction } from "./commands";

export type DeepLinkResult =
  | { ok: true; action: ComposerAction; raw: string }
  | { ok: false; raw: string; reason: string };

export function parseDeepLink(raw: string): DeepLinkResult {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return { ok: false, raw, reason: "That link is not a valid URL." };
  }
  if (url.protocol !== "ultron:") {
    return { ok: false, raw, reason: "Ultron only handles ultron:// links." };
  }

  const target = `${url.hostname}${url.pathname}`.replace(/\/+$/, "").toLowerCase();
  switch (target) {
    case "status":
      return { ok: true, action: { kind: "status" }, raw };
    case "open":
      return { ok: true, action: { kind: "open" }, raw };
    case "new":
    case "clear":
      return { ok: true, action: { kind: "clear" }, raw };
    case "help":
      return { ok: true, action: { kind: "help" }, raw };
    default:
      return {
        ok: false,
        raw,
        reason: "Use ultron://status, ultron://open, ultron://new or ultron://help.",
      };
  }
}
