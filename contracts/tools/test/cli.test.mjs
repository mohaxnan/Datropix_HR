// End-to-end: the `check` command against server documents given with --server-json.
// The "server" here is the contract itself converted to JSON (what a perfectly matching server
// would publish), then deliberately broken. The real server dump is exercised by `npm run check`.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { parse } from "yaml";

const CLI = fileURLToPath(new URL("../src/cli.mjs", import.meta.url));
const contract = () => parse(readFileSync(new URL("../../openapi.yaml", import.meta.url), "utf8"));
const dir = mkdtempSync(join(tmpdir(), "contract-check-"));

function runCheck(serverDocument, name) {
  const file = join(dir, `${name}.json`);
  writeFileSync(file, JSON.stringify(serverDocument));
  return spawnSync(process.execPath, [CLI, "check", "--server-json", file], { encoding: "utf8" });
}

test("a server document equal to the contract passes", () => {
  const result = runCheck(contract(), "same");
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Contract check OK/);
});

test("prose-only differences (descriptions, info, tags) pass", () => {
  const server = contract();
  server.info = { title: "Other", version: "9", license: { name: "UNLICENSED" } };
  server.components.schemas.Money.description = "changed";
  delete server.tags;
  assert.equal(runCheck(server, "prose").status, 0);
});

const driftCases = {
  "Hijri pattern changed": (d) => {
    d.components.schemas.HijriDate.pattern = "^.*$";
  },
  "civil date lost its format": (d) => {
    delete d.components.schemas.CivilDate.format;
  },
  "money became a float": (d) => {
    d.components.schemas.Money = { type: "number" };
  },
  "error code added only on server": (d) => {
    d.components.schemas.ErrorCode.enum.push("TEAPOT");
  },
  "request_id no longer required": (d) => {
    d.components.schemas.ErrorBody.required = ["code", "message", "details"];
  },
  "endpoint missing on server": (d) => {
    delete d.paths["/health"];
  },
  "extra endpoint only on server": (d) => {
    d.paths["/v1/people/employees"] = { get: { operationId: "listEmployees", responses: {} } };
  },
};

for (const [name, mutate] of Object.entries(driftCases)) {
  test(`drift is detected: ${name}`, () => {
    const server = contract();
    mutate(server);
    const result = runCheck(server, name.replaceAll(" ", "-"));
    assert.equal(result.status, 1, `expected exit 1\n${result.stdout}\n${result.stderr}`);
    assert.match(result.stderr, /Contract drift/);
  });
}

test("a broken contract file path is a tool failure (exit 2), not a pass", () => {
  const result = spawnSync(process.execPath, [CLI, "check", "--server-json", join(dir, "missing.json")], {
    encoding: "utf8",
  });
  assert.equal(result.status, 2);
});
