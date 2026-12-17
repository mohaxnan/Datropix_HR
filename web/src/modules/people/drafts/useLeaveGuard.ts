import { useEffect, useState } from 'react';

/**
 * While something is unsaved, a click on a link of the app does not leave the page: the target is kept in
 * `target` until the person decides. Closing or reloading the tab asks through the browser. (The browser's own
 * Back button is not held.)
 */
export function useLeaveGuard(unsaved: boolean) {
  const [target, setTarget] = useState<string | null>(null);
  useEffect(() => {
    if (!unsaved) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    const hold = (event: MouseEvent) => {
      if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
      if (!(link instanceof HTMLAnchorElement) || (link.target && link.target !== '_self')) return;
      if (link.origin !== window.location.origin) return;
      event.preventDefault();
      event.stopPropagation();
      setTarget(`${link.pathname}${link.search}`);
    };
    window.addEventListener('beforeunload', warn);
    // Before React sees the click: the router's links navigate in their own handler.
    document.addEventListener('click', hold, true);
    return () => {
      window.removeEventListener('beforeunload', warn);
      document.removeEventListener('click', hold, true);
    };
  }, [unsaved]);
  return { target, stay: () => setTarget(null) };
}
