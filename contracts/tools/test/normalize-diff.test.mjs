import assert from "node:assert/strict";
import { test } from "node:test";

import { diffDocuments } from "../src/diff.mjs";
import { normalizeDocument } from "../src/normalize.mjs";

const base = () => ({
  openapi: "3.1.0",
  info: { title: "A", version: "1", license: { name: "X" } },
  tags: [{ name: "ops" }],
  paths: {
    "/health": {
      get: {
        tags: ["ops"],
        operationId: "getHealth",
        summary: "hi",
        responses: { 200: { description: "ok", content: { "application/json": { schema: { $ref: "#/components/schemas/H" } } } } },
      },
    },
  },
  components: {
    schemas: {
      H: {
        type: "object",
        description: "prose",
        required: ["b", "a"],
        properties: {
          a: { type: "string", format: "date", examples: ["x"] },
          b: { type: ["null", "string"] },
          description: { type: "string" },
        },
      },
      E: { type: "string", enum: ["B", "A"] },
    },
  },
});

test("prose, tags, info and x- extensions are dropped; structure is kept", () => {
  const doc = base();
  doc["x-internal"] = true;
  doc.components.schemas.H["x-note"] = "n";
  const n = normalizeDocument(doc);
  assert.equal(n.info, undefined);
  assert.equal(n.tags, undefined);
  assert.equal(n["x-internal"], undefined);
  assert.equal(n.paths["/health"].get.summary, undefined);
  assert.equal(n.paths["/health"].get.tags, undefined);
  assert.equal(n.paths["/health"].get.responses["200"].description, undefined);
  assert.equal(n.components.schemas.H.description, undefined);
  assert.equal(n.components.schemas.H["x-note"], undefined);
  assert.equal(n.components.schemas.H.properties.a.examples, undefined);
  assert.equal(n.components.schemas.H.properties.a.format, "date");
  assert.equal(n.paths["/health"].get.operationId, "getHealth");
});

test("a property NAMED description survives (name maps are not stripped)", () => {
  const n = normalizeDocument(base());
  assert.deepEqual(n.components.schemas.H.properties.description, { type: "string" });
});

test("order-free arrays are canonicalized", () => {
  const n = normalizeDocument(base());
  assert.deepEqual(n.components.schemas.H.required, ["a", "b"]);
  assert.deepEqual(n.components.schemas.E.enum, ["A", "B"]);
  assert.deepEqual(n.components.schemas.H.properties.b.type, ["null", "string"]);
});

test("identical documents (up to prose and order) have no differences", () => {
  const other = base();
  other.components.schemas.H.required = ["a", "b"];
  other.components.schemas.H.description = "different prose";
  other.info.title = "Other";
  assert.deepEqual(diffDocuments(normalizeDocument(base()), normalizeDocument(other)), []);
});

test("structural changes are reported with their path and side", () => {
  const server = base();
  delete server.components.schemas.H.properties.a.format;
  server.components.schemas.H.properties.c = { type: "integer" };
  server.components.schemas.H.required = ["a"];
  delete server.components.schemas.E;
  server.paths["/health"].get.operationId = "health";
  const differences = diffDocuments(normalizeDocument(base()), normalizeDocument(server));
  const byPath = Object.fromEntries(differences.map((d) => [d.path, d.kind]));
  assert.equal(byPath["components › schemas › H › properties › a › format"], "only-in-contract");
  assert.equal(byPath["components › schemas › H › properties › c"], "only-in-server");
  assert.equal(byPath["components › schemas › H › required"], "different");
  assert.equal(byPath["components › schemas › E"], "only-in-contract");
  assert.equal(byPath["paths › /health › get › operationId"], "different");
  assert.equal(differences.length, 5);
});
