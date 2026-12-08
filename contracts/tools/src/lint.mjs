// Contract lint: the ADR-0005 / CONSTRAINTS rules that a structural diff cannot see.
// Runs on contracts/openapi.yaml only (the server must then match it via the diff).

const OPEN_API_VERSION = "3.1.0";
const UNVERSIONED_PATHS = new Set(["/health", "/openapi.json"]);
const HTTP_METHODS = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];
const ERROR_RESPONSE_REF = "#/components/schemas/ErrorResponse";
const SNAKE_CASE = /^[a-z][a-z0-9_]*$/;
const UPPER_SNAKE = /^[A-Z][A-Z0-9_]*$/;
const VERSIONED_PATH = /^\/v[1-9][0-9]*\/[a-z0-9_\-/{}]+$/;

/** @returns {string[]} one message per problem; empty when the contract is clean. */
export function lintContract(document) {
  const problems = [];
  if (document.openapi !== OPEN_API_VERSION) {
    problems.push(`openapi must be ${OPEN_API_VERSION} (the version utoipa emits), found ${document.openapi}`);
  }
  if (!document.info?.title || !document.info?.version) {
    problems.push("info.title and info.version are required");
  }
  lintPaths(document, problems);
  lintSchemasEverywhere(document, [], problems);
  lintRefs(document, document, [], problems);
  return problems;
}

function lintPaths(document, problems) {
  const operationIds = new Map();
  for (const [path, item] of Object.entries(document.paths ?? {})) {
    if (!UNVERSIONED_PATHS.has(path) && !VERSIONED_PATH.test(path)) {
      problems.push(`path ${path}: must be /v<N>/<module>/<resource> (or an operational path)`);
    }
    for (const method of HTTP_METHODS) {
      const operation = item[method];
      if (!operation) continue;
      const where = `${method.toUpperCase()} ${path}`;
      if (!operation.operationId) {
        problems.push(`${where}: operationId is required`);
      } else if (operationIds.has(operation.operationId)) {
        problems.push(`${where}: operationId ${operation.operationId} already used by ${operationIds.get(operation.operationId)}`);
      } else {
        operationIds.set(operation.operationId, where);
      }
      const errorSchema = operation.responses?.default?.content?.["application/json"]?.schema;
      if (errorSchema?.$ref !== ERROR_RESPONSE_REF) {
        problems.push(`${where}: responses.default must be application/json ${ERROR_RESPONSE_REF}`);
      }
    }
  }
}

const FLOAT_FORMATS = new Set(["float", "double", "decimal"]);
const INTEGER_FORMATS = new Set(["int32", "int64"]);

// Walks every schema-like node: no floats (money is integer halalas), snake_case property names,
// typed UPPER_SNAKE enums.
function lintSchemasEverywhere(node, path, problems) {
  if (Array.isArray(node)) {
    node.forEach((item, index) => lintSchemasEverywhere(item, [...path, index], problems));
    return;
  }
  if (node === null || typeof node !== "object") return;
  const where = path.join(".");
  const types = Array.isArray(node.type) ? node.type : [node.type];
  if (types.includes("number")) {
    problems.push(`${where}: type number is not allowed (money is Money = integer halalas; use integer)`);
  }
  if (typeof node.format === "string" && FLOAT_FORMATS.has(node.format)) {
    problems.push(`${where}: format ${node.format} is not allowed (no floats on the wire; use integer + int64)`);
  } else if (types.includes("integer") && node.format !== undefined && !INTEGER_FORMATS.has(node.format)) {
    problems.push(`${where}: integer format must be int32 or int64, found ${node.format}`);
  }
  if (Array.isArray(node.enum) && node.type === undefined) {
    // Without a type, generators guess and the UPPER_SNAKE check below would be skipped.
    problems.push(`${where}.enum: an enum needs an explicit type`);
  }
  if (node.properties && typeof node.properties === "object") {
    for (const name of Object.keys(node.properties)) {
      if (!SNAKE_CASE.test(name)) problems.push(`${where}.properties.${name}: field names must be snake_case`);
    }
  }
  if (Array.isArray(node.enum) && types.includes("string")) {
    for (const value of node.enum) {
      if (typeof value === "string" && !UPPER_SNAKE.test(value)) {
        problems.push(`${where}.enum: value ${value} must be UPPER_SNAKE (ADR-0005 rule 8)`);
      }
    }
  }
  for (const [key, value] of Object.entries(node)) {
    lintSchemasEverywhere(value, [...path, key], problems);
  }
}

function lintRefs(root, node, path, problems) {
  if (Array.isArray(node)) {
    node.forEach((item, index) => lintRefs(root, item, [...path, index], problems));
    return;
  }
  if (node === null || typeof node !== "object") return;
  if (typeof node.$ref === "string" && resolvePointer(root, node.$ref) === undefined) {
    problems.push(`${path.join(".")}: $ref ${node.$ref} does not resolve`);
  }
  for (const [key, value] of Object.entries(node)) {
    if (key !== "$ref") lintRefs(root, value, [...path, key], problems);
  }
}

function resolvePointer(root, ref) {
  if (!ref.startsWith("#/")) return undefined; // Only local refs are allowed in this contract.
  let current = root;
  for (const raw of ref.slice(2).split("/")) {
    const segment = raw.replaceAll("~1", "/").replaceAll("~0", "~");
    if (current === null || typeof current !== "object" || !(segment in current)) return undefined;
    current = current[segment];
  }
  return current;
}
