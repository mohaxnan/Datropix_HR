// Structural diff of two normalized documents. Returns a list of differences, each with a
// dotted path (JSON-pointer-like, `~1` for `/` is not used: segments are joined with ` › `).

import { canonicalJson } from "./normalize.mjs";

/**
 * @returns {{path: string, kind: "only-in-contract" | "only-in-server" | "different", contract?: unknown, server?: unknown}[]}
 */
export function diffDocuments(contract, server) {
  const differences = [];
  walk(contract, server, [], differences);
  return differences;
}

function walk(contract, server, path, out) {
  if (isPlainObject(contract) && isPlainObject(server)) {
    const keys = new Set([...Object.keys(contract), ...Object.keys(server)]);
    for (const key of [...keys].sort()) {
      const next = [...path, key];
      if (!(key in server)) {
        out.push({ path: label(next), kind: "only-in-contract", contract: contract[key] });
      } else if (!(key in contract)) {
        out.push({ path: label(next), kind: "only-in-server", server: server[key] });
      } else {
        walk(contract[key], server[key], next, out);
      }
    }
    return;
  }
  if (canonicalJson(contract) !== canonicalJson(server)) {
    out.push({ path: label(path), kind: "different", contract, server });
  }
}

function isPlainObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function label(path) {
  return path.length === 0 ? "(document)" : path.join(" › ");
}

/** Human-readable report, one difference per line. */
export function formatDifferences(differences) {
  return differences
    .map((d) => {
      switch (d.kind) {
        case "only-in-contract":
          return `  - only in contract: ${d.path} = ${canonicalJson(d.contract)}`;
        case "only-in-server":
          return `  + only in server:   ${d.path} = ${canonicalJson(d.server)}`;
        default:
          return `  ~ different:        ${d.path}\n      contract: ${canonicalJson(d.contract)}\n      server:   ${canonicalJson(d.server)}`;
      }
    })
    .join("\n");
}
