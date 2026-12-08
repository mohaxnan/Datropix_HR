/**
 * Maps a stable API error code (contract `ErrorCode`, ADR-0005 rule 8) to a translated user message.
 * The server's English `message` is developer text and is never shown to users.
 */

/** Contract `ErrorCode` values plus `NETWORK` (the request never reached the server). */
export const KNOWN_ERROR_CODES = [
  'VALIDATION_FAILED',
  'UNAUTHENTICATED',
  'FORBIDDEN',
  'NOT_FOUND',
  'METHOD_NOT_ALLOWED',
  'CONFLICT',
  'PAYLOAD_TOO_LARGE',
  'UNSUPPORTED_MEDIA_TYPE',
  'RATE_LIMITED',
  'INTERNAL',
  'SERVICE_UNAVAILABLE',
  'NETWORK',
] as const;

export type KnownErrorCode = (typeof KNOWN_ERROR_CODES)[number];

export function isKnownErrorCode(code: unknown): code is KnownErrorCode {
  return typeof code === 'string' && (KNOWN_ERROR_CODES as readonly string[]).includes(code);
}

/** i18n key of the user message for an error code; unknown codes get the generic loading-error text. */
export function errorMessageKey(code: string | null | undefined): string {
  return isKnownErrorCode(code) ? `error.codes.${code}` : 'state.error.description';
}
