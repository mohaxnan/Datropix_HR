import { useEffect, useSyncExternalStore } from 'react';

// A page whose address does not say where it belongs in the menu tells it here, for as long as it is shown.
let place: string | null = null;
const listeners = new Set<() => void>();

function setPlace(next: string | null): void {
  if (place === next) return;
  place = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** For the page: the menu marks `href` instead of the page's own address; null = its own address. */
export function useTellMenuPlace(href: string | null): void {
  useEffect(() => {
    setPlace(href);
    return () => setPlace(null);
  }, [href]);
}

/** For the menu. */
export const useMenuPlace = (): string | null => useSyncExternalStore(subscribe, () => place);
