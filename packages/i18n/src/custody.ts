import arCustody from '../locales/ar/custody.json' with { type: 'json' };
import enCustody from '../locales/en/custody.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `custody` namespace (asset catalog, handover / return, my custody, clearance — T-0124 web). Lazy: see LAZY_NAMESPACES. */
export const custodyResources = { ar: arCustody, en: enCustody } as const satisfies Record<Locale, unknown>;
