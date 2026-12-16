import { useEffect, useState } from 'react';

/** Wide layout from 768 px; one tree, switched by a media query. */
export function useIsWide(query = '(min-width: 768px)'): boolean {
  const [wide, setWide] = useState(() => typeof window !== 'undefined' && window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const update = () => setWide(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, [query]);
  return wide;
}
