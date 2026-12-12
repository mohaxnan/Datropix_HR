import arReports from '../locales/ar/reports.json' with { type: 'json' };
import enReports from '../locales/en/reports.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `reports` namespace (report catalog + the eight report screens, Excel export — T-0129 web). Lazy: see LAZY_NAMESPACES. */
export const reportsResources = { ar: arReports, en: enReports } as const satisfies Record<Locale, unknown>;
