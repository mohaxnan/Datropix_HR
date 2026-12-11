/**
 * Links to the Keycloak account console (ADR-0017: password, MFA, devices are Keycloak's pages).
 * The base is the realm's account URL, e.g. `https://id.example.sa/realms/datropix/account`, set at
 * build time from `WEB_IDP_ACCOUNT_URL` (vite.config.ts). Not set → the links are not shown.
 * Paths are those of the Keycloak 26 account console (v3).
 */
export interface IdpAccountLinks {
  readonly profile: string;
  readonly security: string;
  readonly devices: string;
}

export function idpAccountLinks(base: string | undefined = import.meta.env.VITE_IDP_ACCOUNT_URL): IdpAccountLinks | null {
  if (!base) return null;
  let url: URL;
  try {
    url = new URL(base);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
  const root = url.href.replace(/\/+$/, '');
  return {
    profile: `${root}/`,
    security: `${root}/account-security/signing-in`,
    devices: `${root}/account-security/device-activity`,
  };
}
