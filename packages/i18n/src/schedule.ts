import arSchedule from '../locales/ar/schedule.json' with { type: 'json' };
import enSchedule from '../locales/en/schedule.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `schedule` namespace (work patterns, roster draft → publish, special cases, my schedule — T-0144w). Lazy: see LAZY_NAMESPACES. */
export const scheduleResources = { ar: arSchedule, en: enSchedule } as const satisfies Record<Locale, unknown>;
