// What a page writes into its address for the person who works on it (filters, an order). A link may carry it, but the way
// back after a session that ended, or into another company, does not: the page remembers it for the person himself.

const byPath = new Map<string, readonly string[]>();

/** The page on screen says which of its parameters these are. */
export function personalParams(keys: readonly string[]): void {
  byPath.set(window.location.pathname, keys);
}

/** The query of the address on screen without them. */
export function withoutPersonalParams(): string {
  const { pathname, search } = window.location;
  const keys = byPath.get(pathname);
  if (!keys || !search) return search;
  const params = new URLSearchParams(search);
  for (const key of keys) params.delete(key);
  const rest = params.toString().replace(/=(?=&|$)/g, '');
  return rest ? `?${rest}` : '';
}
