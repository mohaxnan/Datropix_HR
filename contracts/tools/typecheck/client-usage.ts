// Compile-time test of the generated client (run by `npm run typecheck`, never executed).
// Proves the contract's types reach callers: correct calls type-check, wrong ones do not.

import { createApiClient, type ErrorResponse, type Schemas } from "@datropix/api-client";

const api = createApiClient({ baseUrl: "https://api.example.invalid" });

export async function usage(): Promise<void> {
  const { data, error } = await api.GET("/health");
  if (data) {
    const status: "OK" = data.status;
    const version: string = data.version;
    void status;
    void version;
  }
  if (error) {
    const typed: ErrorResponse = error;
    const requestId: string | null = typed.error.request_id;
    void requestId;
  }

  // @ts-expect-error: unknown path is rejected at compile time.
  await api.GET("/no-such-path");
  // @ts-expect-error: /health has no POST.
  await api.POST("/health");
}

// Wire-convention types are exported and exact.
export const money: Schemas["Money"] = 150050;
export const hijri: Schemas["RecordedDate"] = {
  gregorian: "2027-03-01",
  hijri: "1448-09-23",
  calendar_source: "HIJRI",
};
export const page: Schemas["PageInfo"] = { has_more: false, next_cursor: null };
// @ts-expect-error: next_cursor is required (null, not absent).
export const badPage: Schemas["PageInfo"] = { has_more: false };
// @ts-expect-error: calendar_source only accepts the contract's enum codes.
export const badSource: Schemas["CalendarSource"] = "hijri";
