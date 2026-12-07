// GENERATED from contracts/openapi.yaml by contracts/tools (npm --prefix contracts/tools run generate).
// DO NOT EDIT BY HAND: change the contract, then regenerate.

import createFetchClient, { type Client, type ClientOptions } from "openapi-fetch";

import type { components, paths } from "./schema";

export type { components, operations, paths } from "./schema";

/** Every schema of the contract, e.g. `Schemas["ErrorResponse"]`. */
export type Schemas = components["schemas"];

/** The body of every non-2xx response. */
export type ErrorResponse = Schemas["ErrorResponse"];

/** A typed client for the Datropix HR API. Paths, parameters and bodies are checked at compile time. */
export type ApiClient = Client<paths>;

/**
 * Creates the API client. `baseUrl` is the API origin (e.g. "https://api.example.sa").
 * Error responses are typed as `ErrorResponse` via each operation's `default` response.
 */
export function createApiClient(options: ClientOptions & { baseUrl: string }): ApiClient {
  return createFetchClient<paths>(options);
}
