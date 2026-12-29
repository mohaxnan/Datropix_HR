import { useState } from 'react';
import { keepChoice, readChoice } from './deviceChoice';

export const FOLDED_STORAGE_KEY = 'datropix.nav.folded';

/** The sections of the menu the reader folded on this device (their label keys); none at first. */
export function useFoldedSections(): [readonly string[], (section: string) => void] {
  const [folded, setFolded] = useState(() => (readChoice(FOLDED_STORAGE_KEY) ?? '').split(',').filter(Boolean));
  return [
    folded,
    (section) => {
      const next = folded.includes(section) ? folded.filter((one) => one !== section) : [...folded, section];
      setFolded(next);
      keepChoice(FOLDED_STORAGE_KEY, next.join(','));
    },
  ];
}
