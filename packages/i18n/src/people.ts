import arPeople from '../locales/ar/people.json' with { type: 'json' };
import enPeople from '../locales/en/people.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `people` namespace (employees, org chart, positions, expiring documents — T-0117). Lazy: see LAZY_NAMESPACES. */
export const peopleResources = { ar: arPeople, en: enPeople } as const satisfies Record<Locale, unknown>;
