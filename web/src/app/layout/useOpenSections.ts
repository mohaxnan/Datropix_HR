import { useState } from 'react';
import { keepChoice, readChoice } from './deviceChoice';

export const SECTIONS_STORAGE_KEY = 'datropix.nav.sections';

/** The sections of the menu the reader opened on this device (their label keys); none at first. */
export function useOpenSections(): [readonly string[], (section: string) => void] {
  const [opened, setOpened] = useState(() => (readChoice(SECTIONS_STORAGE_KEY) ?? '').split(',').filter(Boolean));
  return [
    opened,
    (section) => {
      const next = opened.includes(section) ? opened.filter((one) => one !== section) : [...opened, section];
      setOpened(next);
      keepChoice(SECTIONS_STORAGE_KEY, next.join(','));
    },
  ];
}
