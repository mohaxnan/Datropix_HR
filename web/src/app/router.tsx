import { type AnchorHTMLAttributes, type MouseEvent, useSyncExternalStore } from 'react';

/**
 * A minimal client-side router (T-0096): path → page, History API, no dependency.
 * Enough for a handful of flat admin pages; a full router library is a framework-level choice
 * (CONSTRAINTS §4 → ADR) and is proposed as a follow-up when nested routes/params are needed.
 */

const NAVIGATE_EVENT = 'datropix:navigate';

function subscribe(onChange: () => void): () => void {
  window.addEventListener('popstate', onChange);
  window.addEventListener(NAVIGATE_EVENT, onChange);
  return () => {
    window.removeEventListener('popstate', onChange);
    window.removeEventListener(NAVIGATE_EVENT, onChange);
  };
}

function readPath(): string {
  return window.location.pathname;
}

/** The current path; re-renders on back/forward and on `navigate()`. */
export function usePathname(): string {
  return useSyncExternalStore(subscribe, readPath, readPath);
}

function readSearch(): string {
  return window.location.search;
}

/** The current `?query` (with the `?`); re-renders when only the query changes (filters kept in the URL). */
export function useLocationSearch(): string {
  return useSyncExternalStore(subscribe, readSearch, readSearch);
}

/**
 * Go to an in-app path (may carry `?query`) without a page load. `replace`: swap the current history
 * entry (redirects, so Back does not return to a page that only bounces on).
 */
export function navigate(path: string, { replace = false }: { replace?: boolean } = {}): void {
  if (path === `${window.location.pathname}${window.location.search}`) return;
  const samePage = path.split('?')[0] === window.location.pathname;
  if (replace) window.history.replaceState(null, '', path);
  else window.history.pushState(null, '', path);
  // Another page starts at its top: the menu scrolls with the page, so its lower links left the reader below the
  // new title. A filter of the same page and the Back button keep their place.
  if (!samePage) document.documentElement.scrollTop = 0;
  window.dispatchEvent(new Event(NAVIGATE_EVENT));
}

/** True when `href` is the current page or a page under it (`/admin/company` for `/admin/company/x`). */
export function isCurrentPath(href: string, pathname: string): boolean {
  if (href === '/') return pathname === '/';
  return pathname === href || pathname.startsWith(`${href}/`);
}

type LinkProps = AnchorHTMLAttributes<HTMLAnchorElement> & { href: string };

/** An in-app link: a real `<a href>` (open in new tab, copy link work) that navigates without reloading. */
export function Link({ href, onClick, ...props }: LinkProps) {
  function handleClick(event: MouseEvent<HTMLAnchorElement>) {
    onClick?.(event);
    if (event.defaultPrevented) return;
    // Let the browser handle new-tab / download / modified clicks.
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    if (props.target && props.target !== '_self') return;
    event.preventDefault();
    navigate(href);
  }
  return <a href={href} onClick={handleClick} {...props} />;
}
