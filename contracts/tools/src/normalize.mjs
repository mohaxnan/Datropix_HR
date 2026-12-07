// Normalization: turns an OpenAPI document into the canonical form that is compared.
//
// What is DROPPED (prose or presentation, allowed to differ between YAML and server):
//   - top level: info, servers, tags, externalDocs, jsonSchemaDialect
//   - anywhere in a node: description, summary, example, examples, title, externalDocs,
//     operation `tags`, and every `x-*` extension
// What is CANONICALIZED (order carries no meaning):
//   - object keys sorted
//   - `required`, `enum` and `type` arrays sorted
//   - `oneOf` / `anyOf` / `allOf` items and operation `parameters` sorted by canonical JSON
// Everything else (paths, methods, operationIds, status codes, media types, schema structure,
// formats, patterns, $refs, required fields, enum values) must match exactly.

const DROPPED_TOP_LEVEL = new Set(["info", "servers", "tags", "externalDocs", "jsonSchemaDialect"]);
const DROPPED_ANNOTATIONS = new Set([
  "description",
  "summary",
  "example",
  "examples",
  "title",
  "externalDocs",
]);
// Keys whose value is a MAP of user-chosen names (a property called "description" must survive).
const NAME_MAPS = new Set([
  "paths",
  "properties",
  "patternProperties",
  "schemas",
  "responses",
  "content",
  "headers",
  "parameters",
  "requestBodies",
  "securitySchemes",
  "links",
  "callbacks",
  "encoding",
  "variables",
  "$defs",
  "dependentSchemas",
  "webhooks",
  "pathItems",
  "mediaTypes",
]);
const SORTED_SCALAR_ARRAYS = new Set(["required", "enum", "type"]);
const SORTED_NODE_ARRAYS = new Set(["oneOf", "anyOf", "allOf", "parameters"]);

/** Stable JSON text with sorted keys (used for sorting and for reporting). */
export function canonicalJson(value) {
  if (Array.isArray(value)) {
    return `[${value.map(canonicalJson).join(",")}]`;
  }
  if (value !== null && typeof value === "object") {
    const keys = Object.keys(value).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(value[k])}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

/** Returns the canonical form of a whole OpenAPI document (does not modify the input). */
export function normalizeDocument(document) {
  const result = {};
  for (const key of Object.keys(document).sort()) {
    if (DROPPED_TOP_LEVEL.has(key) || key.startsWith("x-")) continue;
    result[key] = normalizeValue(document[key], key);
  }
  return result;
}

function normalizeValue(value, parentKey) {
  if (Array.isArray(value)) {
    const items = value.map((item) => normalizeValue(item, null));
    if (SORTED_SCALAR_ARRAYS.has(parentKey) && items.every((i) => i === null || typeof i !== "object")) {
      return [...items].sort((a, b) => String(a).localeCompare(String(b)));
    }
    if (SORTED_NODE_ARRAYS.has(parentKey)) {
      return [...items].sort((a, b) => canonicalJson(a).localeCompare(canonicalJson(b)));
    }
    return items;
  }
  if (value === null || typeof value !== "object") {
    return value;
  }
  // `parameters` is an array inside operations (handled above) and a name map under
  // `components`; only the map form reaches this point.
  const isNameMap = NAME_MAPS.has(parentKey);
  const result = {};
  for (const key of Object.keys(value).sort()) {
    if (!isNameMap && (DROPPED_ANNOTATIONS.has(key) || key.startsWith("x-") || (key === "tags" && Array.isArray(value[key])))) {
      continue;
    }
    // Inside a name map the keys are names: their values are ordinary nodes.
    result[key] = normalizeValue(value[key], isNameMap ? null : key);
  }
  return result;
}
