import { useCallback, useEffect, useRef, useState } from 'react';
import { navigate } from '@/app/router';

/** Where the person wanted to go: a page of the app, or back by so many entries of the browser's history. */
type Target = { path: string } | { back: number };

/** Marks the entry below the held one. */
const HELD = 'datropixHeld';
/** Marks the held entry itself: a part of the page that is made anew, or the page come back to, knows that it stands twice. */
const TOP = 'datropixHeldTop';
/** Nothing to go back to (the page was opened in a new tab): the browser says nothing, so wait this long. */
const NO_ENTRY_MS = 600;

/** One `useLeaveGuard` of the page. */
interface Guard {
  dirty: boolean;
  ask: (target: Target) => void;
}

// A page may have several guards (one of a card, one of the page around it). The history is one, so they share what was done to it, and the
// page is only left without a question when none of them has something unsaved.
const guards = new Set<Guard>();
/** Set while the page stands twice in the history. */
let held = false;
/** Set while a guard itself goes back by one entry. */
let then: (() => void) | null = null;
let url = '';

const marked = (state: unknown, mark: string) => !!(state as Record<string, unknown> | null)?.[mark];
const unsavedOne = () => [...guards].find((guard) => guard.dirty);

function goTo(path: string, options?: { replace?: boolean }) {
  if (!held) return navigate(path, options);
  held = false;
  then = () => navigate(path, options);
  window.history.back();
}

function warn(event: BeforeUnloadEvent) {
  if (unsavedOne()) event.preventDefault();
}

function hold(event: MouseEvent) {
  if (!held || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
  if (!(link instanceof HTMLAnchorElement) || (link.target && link.target !== '_self')) return;
  if (link.origin !== window.location.origin) return;
  event.preventDefault();
  event.stopPropagation();
  const path = `${link.pathname}${link.search}`;
  const unsaved = unsavedOne();
  if (unsaved) unsaved.ask({ path });
  else goTo(path);
}

function back(event: PopStateEvent) {
  const next = then;
  const twin = marked(event.state, HELD);
  const unsaved = unsavedOne();
  if (next) {
    then = null;
    event.stopImmediatePropagation();
    window.history.replaceState(null, '', url);
    next();
  } else if (held && unsaved) {
    event.stopImmediatePropagation();
    window.history.pushState({ [TOP]: true }, '', url);
    unsaved.ask({ back: twin ? 2 : 1 });
  } else if (held && twin) {
    // Everything is saved: one press of Back is enough.
    held = false;
    event.stopImmediatePropagation();
    window.history.replaceState(null, '', url);
    window.history.back();
  }
}

function enter(guard: Guard) {
  guards.add(guard);
  if (guards.size > 1) return;
  held = marked(window.history.state, TOP);
  window.addEventListener('beforeunload', warn);
  // Both before the router: its links navigate in their own handler, and it reads the address on `popstate`.
  document.addEventListener('click', hold, true);
  window.addEventListener('popstate', back, true);
}

/** With the last guard the page is gone: what was done to the history belongs to it alone. */
function exit(guard: Guard) {
  guards.delete(guard);
  if (guards.size > 0) return;
  held = false;
  then = null;
  window.removeEventListener('beforeunload', warn);
  document.removeEventListener('click', hold, true);
  window.removeEventListener('popstate', back, true);
}

/**
 * While something is unsaved, neither a link of the app nor the browser's Back leaves the page: the wish is kept
 * in `asking` until the person decides. Closing or reloading the tab asks through the browser.
 *
 * Back cannot be refused, so the page stands twice in the history from the first unsaved entry on: Back then lands
 * on its twin and nothing is lost. `goTo` takes the second entry away again before it opens another page; use it
 * instead of `navigate` on the guarded page. `home` = where "leave" goes when there is nothing to go back to.
 * Of several guards on one page the one with something unsaved asks.
 */
export function useLeaveGuard(unsaved: boolean, home: string) {
  const [target, setTarget] = useState<Target | null>(null);
  const [guard] = useState<Guard>(() => ({ dirty: unsaved, ask: setTarget }));
  const mounted = useRef(true);

  useEffect(() => {
    guard.dirty = unsaved;
    // The first save of a new person changes the address.
    url = `${window.location.pathname}${window.location.search}`;
  });

  useEffect(() => {
    mounted.current = true;
    enter(guard);
    return () => {
      mounted.current = false;
      exit(guard);
    };
  }, [guard]);

  useEffect(() => {
    if (!unsaved || held) return;
    held = true;
    window.history.replaceState({ [HELD]: true }, '', url);
    window.history.pushState({ [TOP]: true }, '', url);
  }, [unsaved]);

  const leave = useCallback(() => {
    if (!target) return;
    setTarget(null);
    if ('path' in target) return goTo(target.path);
    held = false;
    window.history.go(-target.back);
    window.setTimeout(() => {
      if (mounted.current) navigate(home);
    }, NO_ENTRY_MS);
  }, [target, home]);

  return { asking: target !== null, stay: () => setTarget(null), leave, goTo };
}
