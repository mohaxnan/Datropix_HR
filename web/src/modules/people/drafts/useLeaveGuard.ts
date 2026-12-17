import { useCallback, useEffect, useRef, useState } from 'react';
import { navigate } from '@/app/router';

/** Where the person wanted to go: a page of the app, or back by so many entries of the browser's history. */
type Target = { path: string } | { back: number };

/** Marks the entry below the held one. */
const HELD = 'datropixHeld';
/** Nothing to go back to (the page was opened in a new tab): the browser says nothing, so wait this long. */
const NO_ENTRY_MS = 600;

/**
 * While something is unsaved, neither a link of the app nor the browser's Back leaves the page: the wish is kept
 * in `asking` until the person decides. Closing or reloading the tab asks through the browser.
 *
 * Back cannot be refused, so the page stands twice in the history from the first unsaved entry on: Back then lands
 * on its twin and nothing is lost. `goTo` takes the second entry away again before it opens another page; use it
 * instead of `navigate` on the guarded page. `home` = where "leave" goes when there is nothing to go back to.
 */
export function useLeaveGuard(unsaved: boolean, home: string) {
  const [target, setTarget] = useState<Target | null>(null);
  const dirty = useRef(unsaved);
  const held = useRef(false);
  const url = useRef('');
  /** Set while this hook itself goes back by one entry. */
  const then = useRef<(() => void) | null>(null);
  const mounted = useRef(true);

  useEffect(() => {
    dirty.current = unsaved;
    // The first save of a new person changes the address.
    url.current = `${window.location.pathname}${window.location.search}`;
  });

  useEffect(() => {
    if (!unsaved || held.current) return;
    held.current = true;
    window.history.replaceState({ [HELD]: true }, '', url.current);
    window.history.pushState(null, '', url.current);
  }, [unsaved]);

  const goTo = useCallback((path: string, options?: { replace?: boolean }) => {
    if (!held.current) return navigate(path, options);
    held.current = false;
    then.current = () => navigate(path, options);
    window.history.back();
  }, []);

  useEffect(() => {
    mounted.current = true;
    const warn = (event: BeforeUnloadEvent) => {
      if (dirty.current) event.preventDefault();
    };
    const hold = (event: MouseEvent) => {
      if (!held.current || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
      if (!(link instanceof HTMLAnchorElement) || (link.target && link.target !== '_self')) return;
      if (link.origin !== window.location.origin) return;
      event.preventDefault();
      event.stopPropagation();
      const path = `${link.pathname}${link.search}`;
      if (dirty.current) setTarget({ path });
      else goTo(path);
    };
    const back = (event: PopStateEvent) => {
      const next = then.current;
      const twin = !!(event.state as Record<string, unknown> | null)?.[HELD];
      if (next) {
        then.current = null;
        event.stopImmediatePropagation();
        window.history.replaceState(null, '', url.current);
        next();
      } else if (held.current && dirty.current) {
        event.stopImmediatePropagation();
        window.history.pushState(null, '', url.current);
        setTarget({ back: twin ? 2 : 1 });
      } else if (held.current && twin) {
        // Everything is saved: one press of Back is enough.
        held.current = false;
        event.stopImmediatePropagation();
        window.history.replaceState(null, '', url.current);
        window.history.back();
      }
    };
    window.addEventListener('beforeunload', warn);
    // Both before the router: its links navigate in their own handler, and it reads the address on `popstate`.
    document.addEventListener('click', hold, true);
    window.addEventListener('popstate', back, true);
    return () => {
      mounted.current = false;
      window.removeEventListener('beforeunload', warn);
      document.removeEventListener('click', hold, true);
      window.removeEventListener('popstate', back, true);
    };
  }, [goTo]);

  const leave = useCallback(() => {
    if (!target) return;
    setTarget(null);
    if ('path' in target) return goTo(target.path);
    held.current = false;
    window.history.go(-target.back);
    window.setTimeout(() => {
      if (mounted.current) navigate(home);
    }, NO_ENTRY_MS);
  }, [target, goTo, home]);

  return { asking: target !== null, stay: () => setTarget(null), leave, goTo };
}
