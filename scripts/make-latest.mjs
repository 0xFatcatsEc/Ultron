#!/usr/bin/env node
import { readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const PLATFORM_KEYS = [
  "linux-x86_64",
  "linux-aarch64",
  "windows-x86_64",
  "windows-aarch64",
  "darwin-x86_64",
  "darwin-aarch64",
];

const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

export function buildManifest({ version, notes = "", pubDate, baseUrl, platforms }) {
  if (typeof version !== "string" || !SEMVER.test(version)) {
    throw new Error(`Invalid version "${version}". Use semver without a leading "v".`);
  }
  if (typeof baseUrl !== "string" || !/^https:\/\//.test(baseUrl)) {
    throw new Error("The release base URL must be an https URL.");
  }
  const base = baseUrl.replace(/\/+$/, "");
  const manifestPlatforms = {};
  for (const [key, entry] of Object.entries(platforms)) {
    if (!PLATFORM_KEYS.includes(key)) {
      throw new Error(`Unknown platform "${key}". Expected one of: ${PLATFORM_KEYS.join(", ")}.`);
    }
    const signature = String(entry.signature ?? "").trim();
    const fileName = String(entry.fileName ?? "").trim();
    if (!signature || !fileName) {
      throw new Error(`Platform "${key}" needs both an artifact file and a non-empty signature.`);
    }
    manifestPlatforms[key] = { signature, url: `${base}/${fileName}` };
  }
  if (Object.keys(manifestPlatforms).length === 0) {
    throw new Error("At least one platform artifact is required.");
  }
  return {
    version,
    notes,
    pub_date: pubDate ?? new Date().toISOString(),
    platforms: manifestPlatforms,
  };
}

export function manifestFromArtifacts({ version, notes, pubDate, baseUrl, artifacts }) {
  const platforms = {};
  for (const [key, artifactPath] of Object.entries(artifacts)) {
    let signature;
    try {
      signature = readFileSync(`${artifactPath}.sig`, "utf8");
    } catch {
      throw new Error(`Missing signature file for ${artifactPath} (expected ${artifactPath}.sig).`);
    }
    platforms[key] = { fileName: basename(artifactPath), signature };
  }
  return buildManifest({ version, notes, pubDate, baseUrl, platforms });
}

const isMain =
  process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  const args = process.argv.slice(2);
  const options = { artifacts: {} };
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    const value = args[index + 1];
    if (arg === "--version") {
      options.version = value;
      index += 1;
    } else if (arg === "--base-url") {
      options.baseUrl = value;
      index += 1;
    } else if (arg === "--notes") {
      options.notes = value ?? "";
      index += 1;
    } else if (arg === "--pub-date") {
      options.pubDate = value;
      index += 1;
    } else if (arg === "--out") {
      options.out = value;
      index += 1;
    } else if (arg === "--platform") {
      const separator = (value ?? "").indexOf("=");
      if (separator <= 0) {
        console.error('Usage: --platform <platform-key>=<artifact-path>');
        process.exit(2);
      }
      options.artifacts[value.slice(0, separator)] = value.slice(separator + 1);
      index += 1;
    } else if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: node scripts/make-latest.mjs --version <x.y.z> --base-url <https://...> --out <latest.json> [--notes <text>] [--pub-date <iso>] --platform <key>=<artifact> [...]",
      );
      process.exit(0);
    } else {
      console.error(`Unknown option: ${arg}`);
      process.exit(2);
    }
  }
  if (!options.version || !options.baseUrl || !options.out) {
    console.error("--version, --base-url and --out are required.");
    process.exit(2);
  }
  try {
    const manifest = manifestFromArtifacts(options);
    const outPath = options.out === "-" ? null : options.out;
    const text = `${JSON.stringify(manifest, null, 2)}\n`;
    if (outPath) {
      writeFileSync(outPath, text);
      console.log(`Wrote ${outPath} for ${manifest.version} (${Object.keys(manifest.platforms).join(", ")}).`);
    } else {
      process.stdout.write(text);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}
