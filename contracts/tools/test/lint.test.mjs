import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { parse } from "yaml";

import { lintContract } from "../src/lint.mjs";

const CONTRACT_URL = new URL("../../openapi.yaml", import.meta.url);
const contract = () => parse(readFileSync(CONTRACT_URL, "utf8"));

const errorDefault = {
  description: "error",
  content: { "application/json": { schema: { $ref: "#/components/schemas/ErrorResponse" } } },
};

test("the real contract is lint-clean", () => {
  assert.deepEqual(lintContract(contract()), []);
});

test("each ADR-0005 / CONSTRAINTS rule is enforced", () => {
  const doc = contract();
  doc.paths["/people/employees"] = {
    get: { operationId: "getHealth", responses: { 200: { description: "ok" } } },
  };
  doc.components.schemas.Salary = { type: "number" };
  doc.components.schemas.Bad = {
    type: "object",
    properties: { employeeName: { type: "string" }, ref: { $ref: "#/components/schemas/Missing" } },
  };
  doc.components.schemas.Status = { type: "string", enum: ["active"] };
  const problems = lintContract(doc).join("\n");
  assert.match(problems, /\/people\/employees: must be \/v<N>/);
  assert.match(problems, /operationId getHealth already used/);
  assert.match(problems, /GET \/people\/employees: responses.default must be/);
  assert.match(problems, /Salary: type number is not allowed/);
  assert.match(problems, /properties.employeeName: field names must be snake_case/);
  assert.match(problems, /\$ref #\/components\/schemas\/Missing does not resolve/);
  assert.match(problems, /value active must be UPPER_SNAKE/);
});

test("floats hidden behind integer or a format are rejected (T-0031)", () => {
  const doc = contract();
  doc.components.schemas.Rate = { type: "integer", format: "double" };
  doc.components.schemas.Ratio = { type: "string", format: "float" };
  doc.components.schemas.Odd = { type: "integer", format: "uint8" };
  doc.components.schemas.Fine = { type: "integer", format: "int32" };
  const problems = lintContract(doc).join("\n");
  assert.match(problems, /Rate: format double is not allowed/);
  assert.match(problems, /Ratio: format float is not allowed/);
  assert.match(problems, /Odd: integer format must be int32 or int64, found uint8/);
  assert.doesNotMatch(problems, /Fine/);
});

test("an enum without a type is rejected (T-0031)", () => {
  const doc = contract();
  doc.components.schemas.Status = { enum: ["active", "INACTIVE"] };
  doc.components.schemas.Typed = { type: "string", enum: ["ACTIVE"] };
  const problems = lintContract(doc).join("\n");
  assert.match(problems, /Status.enum: an enum needs an explicit type/);
  assert.doesNotMatch(problems, /Typed/);
});

test("a versioned, well-formed operation passes", () => {
  const doc = contract();
  doc.paths["/v1/people/employees/{employee_id}"] = {
    get: { operationId: "getEmployee", responses: { 200: { description: "ok" }, default: errorDefault } },
  };
  assert.deepEqual(lintContract(doc), []);
});

test("the OpenAPI version must be the one the server emits", () => {
  const doc = contract();
  doc.openapi = "3.0.3";
  assert.match(lintContract(doc).join("\n"), /openapi must be 3.1.0/);
});
