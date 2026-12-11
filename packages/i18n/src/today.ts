import arToday from '../locales/ar/today.json' with { type: 'json' };
import enToday from '../locales/en/today.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `today` namespace (the "Today" board, T-0119). Lazy: see LAZY_NAMESPACES. */
export const todayResources = { ar: arToday, en: enToday } as const satisfies Record<Locale, unknown>;
