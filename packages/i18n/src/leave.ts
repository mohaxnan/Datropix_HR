import arLeave from '../locales/ar/leave.json' with { type: 'json' };
import enLeave from '../locales/en/leave.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `leave` namespace (my leave, HR balances, team calendar, leave types + holidays — T-0118 web). Lazy: see LAZY_NAMESPACES. */
export const leaveResources = { ar: arLeave, en: enLeave } as const satisfies Record<Locale, unknown>;
