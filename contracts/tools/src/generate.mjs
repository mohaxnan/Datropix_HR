// Generates packages/api-client/src/{schema.d.ts,index.ts} from contracts/openapi.yaml.
// The client is generated from the YAML ONLY (ADR-0005), never from the server document.

import openapiTS, { astToString } from "openapi-typescript";
import { pathToFileURL } from "node:url";

const BANNER = [
  "// GENERATED from contracts/openapi.yaml by contracts/tools (npm --prefix contracts/tools run generate).",
  "// DO NOT EDIT BY HAND: change the contract, then regenerate.",
  "",
].join("\n");

// The runtime entry point. Static text, but generated with the types so the whole package is
// produced by one command and checked for freshness together.
const INDEX_TS = `${BANNER}
import createFetchClient, { type Client, type ClientOptions } from "openapi-fetch";

import type { components, paths } from "./schema";

export type { components, operations, paths } from "./schema";

/** Every schema of the contract, e.g. \`Schemas["ErrorResponse"]\`. */
export type Schemas = components["schemas"];

/** The body of every non-2xx response. */
export type ErrorResponse = Schemas["ErrorResponse"];

/** A typed client for the Datropix HR API. Paths, parameters and bodies are checked at compile time. */
export type ApiClient = Client<paths>;

/**
 * Creates the API client. \`baseUrl\` is the API origin (e.g. "https://api.example.sa").
 * Error responses are typed as \`ErrorResponse\` via each operation's \`default\` response.
 */
export function createApiClient(options: ClientOptions & { baseUrl: string }): ApiClient {
  return createFetchClient<paths>(options);
}
`;

/** @returns {Promise<{"schema.d.ts": string, "index.ts": string}>} file name → content (LF). */
export async function generateClientFiles(contractPath) {
  const ast = await openapiTS(pathToFileURL(contractPath), {
    alphabetize: true,
    exportType: false,
    enumValues: false,
  });
  const schema = `${BANNER}\n${astToString(ast)}`;
  return {
    "schema.d.ts": toLf(schema),
    "index.ts": toLf(INDEX_TS),
  };
}

function toLf(text) {
  const lf = text.replaceAll("\r\n", "\n");
  return lf.endsWith("\n") ? lf : `${lf}\n`;
}
