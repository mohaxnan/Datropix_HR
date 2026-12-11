import arTime from '../locales/ar/time.json' with { type: 'json' };
import enTime from '../locales/en/time.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `time` namespace (shifts, punches + import, daily board, monthly calendar + summary, corrections — T-0120 web). Lazy: see LAZY_NAMESPACES. */
export const timeResources = { ar: arTime, en: enTime } as const satisfies Record<Locale, unknown>;
