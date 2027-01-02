import arPayrun from '../locales/ar/payrun.json' with { type: 'json' };
import enPayrun from '../locales/en/payrun.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `payrun` namespace: the later words of the payroll run page and its timeline (T-0278), beside the full `payroll`. Lazy: see LAZY_NAMESPACES. */
export const payrunResources = { ar: arPayrun, en: enPayrun } as const satisfies Record<Locale, unknown>;
