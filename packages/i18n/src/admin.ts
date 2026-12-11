import arAdmin from '../locales/ar/admin.json' with { type: 'json' };
import enAdmin from '../locales/en/admin.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `admin` namespace (company profile, legal entities, settings, audit, not-found). Lazy: see LAZY_NAMESPACES. */
export const adminResources = { ar: arAdmin, en: enAdmin } as const satisfies Record<Locale, unknown>;
