import arTrips from '../locales/ar/trips.json' with { type: 'json' };
import enTrips from '../locales/en/trips.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `trips` namespace (business trips: my trips, the employees', request form, details, T-0270 web). Lazy: see LAZY_NAMESPACES. */
export const tripsResources = { ar: arTrips, en: enTrips } as const satisfies Record<Locale, unknown>;
