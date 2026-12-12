import arLetters from '../locales/ar/letters.json' with { type: 'json' };
import enLetters from '../locales/en/letters.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `letters` namespace (request a letter, my letters, HR list, templates, public verification — T-0123 web). Lazy: see LAZY_NAMESPACES. */
export const lettersResources = { ar: arLetters, en: enLetters } as const satisfies Record<Locale, unknown>;
