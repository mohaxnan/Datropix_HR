import { useEffect, useRef } from 'react';

// The title of the browser tab: of the page that is open, else the name of the app.

let appName = '';
/** The heads that are mounted, the youngest last: a page in the place of a list that stays mounted wins over it. */
const open: Array<{ title: string }> = [];

function show() {
  document.title = open.at(-1)?.title ?? appName;
}

/** What the tab says while no page names itself; in the language of the app. */
export function setAppName(name: string): void {
  appName = name;
  show();
}

/** Names the browser tab while the caller is mounted: `‹tab› - ‹page›`, from the narrowest to the widest. */
export function usePageTitle(...parts: ReadonlyArray<string | undefined>): void {
  const title = parts.filter(Boolean).join(' - ');
  const mine = useRef({ title });
  useEffect(() => {
    const entry = mine.current;
    open.push(entry);
    return () => {
      open.splice(open.indexOf(entry), 1);
      show();
    };
  }, []);
  useEffect(() => {
    mine.current.title = title;
    show();
  }, [title]);
}
