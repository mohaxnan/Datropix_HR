import { type RefObject, useEffect, useRef } from 'react';

/** In a strip that scrolls sideways (tabs on a phone) the entry that is open comes wholly into view. */
export function useCurrentInView<E extends HTMLElement>(current: string | undefined): RefObject<E | null> {
  const strip = useRef<E>(null);
  useEffect(() => {
    // Only the strip moves, never the page. Offsets work in both directions of writing.
    const box = strip.current;
    const entry = box?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!box || !entry || box.scrollWidth <= box.clientWidth) return;
    const outer = box.getBoundingClientRect();
    const inner = entry.getBoundingClientRect();
    box.scrollLeft += inner.x + inner.width / 2 - (outer.x + outer.width / 2);
  }, [current]);
  return strip;
}
