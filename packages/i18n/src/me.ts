import arMe from '../locales/ar/me.json' with { type: 'json' };
import enMe from '../locales/en/me.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `me` namespace (employee self-service home, my payslips, my violations — T-0126 web). Lazy: see LAZY_NAMESPACES. */
export const meResources = { ar: arMe, en: enMe } as const satisfies Record<Locale, unknown>;
