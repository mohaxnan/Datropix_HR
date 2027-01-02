import arTransfers from '../locales/ar/transfers.json' with { type: 'json' };
import enTransfers from '../locales/en/transfers.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `transfers` namespace (the payment page of a run by way of payment, and the log of transfers, T-0261). Lazy: see LAZY_NAMESPACES. */
export const transfersResources = { ar: arTransfers, en: enTransfers } as const satisfies Record<Locale, unknown>;
