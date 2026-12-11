/**
 * Leaving the app for Keycloak is a full page load. Kept behind one object so tests can observe it
 * (jsdom cannot navigate) and so the URL check lives in one place.
 */
export const browser = {
  assign(url: string): void {
    window.location.assign(url);
  },
};

/**
 * The contract says "send the browser to `authorize_url`; never build or change it". We still refuse
 * anything that is not an absolute http(s) URL (a `javascript:` URL would run in our origin).
 */
export function isSafeExternalUrl(raw: string | null | undefined): raw is string {
  if (!raw) return false;
  try {
    const url = new URL(raw);
    return url.protocol === 'https:' || url.protocol === 'http:';
  } catch {
    return false;
  }
}
