import arTickets from '../locales/ar/tickets.json' with { type: 'json' };
import enTickets from '../locales/en/tickets.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `tickets` namespace (flight tickets: my requests, the employees', request form, details, T-0297 web). Lazy: see LAZY_NAMESPACES. */
export const ticketsResources = { ar: arTickets, en: enTickets } as const satisfies Record<Locale, unknown>;
