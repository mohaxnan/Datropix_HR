#!/usr/bin/env node
// Contract tooling entry point.
//
//   node src/cli.mjs check [--server-json <file>]
//       1. lint contracts/openapi.yaml (ADR-0005 rules)
//       2. get the server document: from --server-json, or by running
//          `cargo run -p api --bin dump-openapi` (same document as GET /openapi.json)
//       3. normalize both and diff them; any difference fails
//       4. check packages/api-client is up to date with the contract
//   node src/cli.mjs generate
//       regenerate packages/api-client/src from contracts/openapi.yaml
//
// Exit codes: 0 = OK, 1 = contract problem (lint, drift, stale client), 2 = tool failure.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parse as parseYaml } from "yaml";

import { diffDocuments, formatDifferences } from "./diff.mjs";
import { generateClientFiles } from "./generate.mjs";
import { lintContract } from "./lint.mjs";
import { normalizeDocument } from "./normalize.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const CONTRACT_PATH = join(REPO_ROOT, "contracts", "openapi.yaml");
const CLIENT_SRC = join(REPO_ROOT, "packages", "api-client", "src");
const BACKEND_MANIFEST = join(REPO_ROOT, "backend", "Cargo.toml");

class ContractProblem extends Error {}

function loadContract() {
  return parseYaml(readFileSync(CONTRACT_PATH, "utf8"));
}

function loadServerDocument(serverJsonPath) {
  if (serverJsonPath) {
    return JSON.parse(readFileSync(resolve(serverJsonPath), "utf8"));
  }
  const output = execFileSync(
    "cargo",
    ["run", "--quiet", "--manifest-path", BACKEND_MANIFEST, "-p", "api", "--bin", "dump-openapi"],
    { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "inherit"] },
  );
  return JSON.parse(output);
}

async function check(args) {
  const serverJsonIndex = args.indexOf("--server-json");
  const serverJsonPath = serverJsonIndex >= 0 ? args[serverJsonIndex + 1] : undefined;
  if (serverJsonIndex >= 0 && !serverJsonPath) throw new Error("--server-json needs a file path");

  const contract = loadContract();
  const failures = [];

  const lintProblems = lintContract(contract);
  if (lintProblems.length > 0) {
    failures.push(`Contract lint (${lintProblems.length}):\n${lintProblems.map((p) => `  - ${p}`).join("\n")}`);
  }

  const server = loadServerDocument(serverJsonPath);
  const differences = diffDocuments(normalizeDocument(contract), normalizeDocument(server));
  if (differences.length > 0) {
    failures.push(
      `Contract drift: contracts/openapi.yaml and the server's /openapi.json differ (${differences.length}):\n${formatDifferences(differences)}`,
    );
  }

  const stale = await staleClientFiles();
  if (stale.length > 0) {
    failures.push(
      `Generated client is stale: ${stale.join(", ")}.\n  Run: npm --prefix contracts/tools run generate`,
    );
  }

  if (failures.length > 0) {
    throw new ContractProblem(failures.join("\n\n"));
  }
  console.log("Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date.");
}

async function staleClientFiles() {
  const expected = await generateClientFiles(CONTRACT_PATH);
  return Object.entries(expected)
    .filter(([name, content]) => readOrEmpty(join(CLIENT_SRC, name)).replaceAll("\r\n", "\n") !== content)
    .map(([name]) => `packages/api-client/src/${name}`);
}

function readOrEmpty(path) {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return "";
  }
}

async function generate() {
  const lintProblems = lintContract(loadContract());
  if (lintProblems.length > 0) {
    throw new ContractProblem(`Fix the contract first:\n${lintProblems.map((p) => `  - ${p}`).join("\n")}`);
  }
  const files = await generateClientFiles(CONTRACT_PATH);
  mkdirSync(CLIENT_SRC, { recursive: true });
  for (const [name, content] of Object.entries(files)) {
    writeFileSync(join(CLIENT_SRC, name), content, "utf8");
    console.log(`wrote packages/api-client/src/${name}`);
  }
}

const [command, ...args] = process.argv.slice(2);
const commands = { check, generate };
if (!commands[command]) {
  console.error("usage: cli.mjs <check [--server-json <file>] | generate>");
  process.exit(2);
}
try {
  await commands[command](args);
} catch (error) {
  if (error instanceof ContractProblem) {
    console.error(error.message);
    process.exit(1);
  }
  console.error(`contract tool failed: ${error.message}`);
  process.exit(2);
}
