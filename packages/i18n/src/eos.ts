import arEos from '../locales/ar/eos.json' with { type: 'json' };
import enEos from '../locales/en/eos.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `eos` namespace (end-of-service calculator, settlements, printable settlement — T-0122 web). Lazy: see LAZY_NAMESPACES. */
export const eosResources = { ar: arEos, en: enEos } as const satisfies Record<Locale, unknown>;
