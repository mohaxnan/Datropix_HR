import arLoans from '../locales/ar/loans.json' with { type: 'json' };
import enLoans from '../locales/en/loans.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `loans` namespace (request, my loans, HR list, schedule, early settlement — T-0122 web). Lazy: see LAZY_NAMESPACES. */
export const loansResources = { ar: arLoans, en: enLoans } as const satisfies Record<Locale, unknown>;
