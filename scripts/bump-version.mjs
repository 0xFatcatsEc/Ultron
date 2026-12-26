#!/usr/bin/env node
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

export function isValidVersion(version) {
  return typeof version === "string" && SEMVER.test(version);
}

function updateJsonFile(root, relative, nextVersion, changes, dryRun) {
  const path = join(root, relative);
  if (!existsSync(path)) {
    return;
  }
  const before = readFileSync(path, "utf8");
  const data = JSON.parse(before);
  const from = typeof data.version === "string" ? data.version : "";
  let touched = false;
  if (data.version !== nextVersion) {
    data.version = nextVersion;
    touched = true;
  }
  if (relative === "package-lock.json" && data.packages?.[""]) {
    if (data.packages[""].version !== nextVersion) {
      data.packages[""].version = nextVersion;
      touched = true;
    }
  }
  if (!touched) {
    return;
  }
  changes.push({ file: relative, from, to: nextVersion });
  if (!dryRun) {
    writeFileSync(path, `${JSON.stringify(data, null, 2)}\n`);
  }
}

function updateCargoToml(root, relative, nextVersion, changes, dryRun) {
  const path = join(root, relative);
  if (!existsSync(path)) {
    return;
  }
  const before = readFileSync(path, "utf8");
  const section = /^\[package\][\s\S]*?(?=^\[|\Z)/m.exec(before);
  if (!section) {
    return;
  }
  const block = section[0];
  const versionLine = /^version = "([^"]+)"/m.exec(block);
  if (!versionLine || versionLine[1] === nextVersion) {
    return;
  }
  const nextBlock = block.replace(/^version = "[^"]+"/m, `version = "${nextVersion}"`);
  const after = before.replace(block, nextBlock);
  changes.push({ file: relative, from: versionLine[1], to: nextVersion });
  if (!dryRun) {
    writeFileSync(path, after);
  }
}

function updateCargoLock(root, relative, nextVersion, changes, dryRun) {
  const path = join(root, relative);
  if (!existsSync(path)) {
    return;
  }
  const before = readFileSync(path, "utf8");
  const pattern = /(\[\[package\]\]\nname = "ultron-desktop"\nversion = ")([^"]+)(")/;
  const match = pattern.exec(before);
  if (!match || match[2] === nextVersion) {
    return;
  }
  const after = before.replace(pattern, `$1${nextVersion}$3`);
  changes.push({ file: relative, from: match[2], to: nextVersion });
  if (!dryRun) {
    writeFileSync(path, after);
  }
}

export function bumpVersion(root, nextVersion, { dryRun = false } = {}) {
  if (!isValidVersion(nextVersion)) {
    throw new Error(`Invalid version "${nextVersion}". Use semver without a leading "v", for example 0.2.0.`);
  }
  const changes = [];
  updateJsonFile(root, "package.json", nextVersion, changes, dryRun);
  updateJsonFile(root, "package-lock.json", nextVersion, changes, dryRun);
  updateJsonFile(root, "src-tauri/tauri.conf.json", nextVersion, changes, dryRun);
  updateCargoToml(root, "src-tauri/Cargo.toml", nextVersion, changes, dryRun);
  updateCargoLock(root, "src-tauri/Cargo.lock", nextVersion, changes, dryRun);
  return changes;
}

const isMain =
  process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  const args = process.argv.slice(2);
  let root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  let dryRun = false;
  const positional = [];
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index];
    if (arg === "--root") {
      root = resolve(args[index + 1] ?? ".");
      index += 1;
    } else if (arg === "--dry-run") {
      dryRun = true;
    } else {
      positional.push(arg);
    }
  }
  const version = positional[0];
  if (!version) {
    console.error("Usage: node scripts/bump-version.mjs <version> [--root <dir>] [--dry-run]");
    process.exit(2);
  }
  try {
    const changes = bumpVersion(root, version, { dryRun });
    if (changes.length === 0) {
      console.log(`Already at ${version}.`);
    }
    for (const change of changes) {
      console.log(
        `${change.file}: ${change.from || "(none)"} -> ${change.to}${dryRun ? " (dry run)" : ""}`,
      );
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
}
