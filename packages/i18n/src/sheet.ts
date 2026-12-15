import arSheet from '../locales/ar/sheet.json' with { type: 'json' };
import enSheet from '../locales/en/sheet.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `sheet` namespace (the monthly attendance sheet, T-0149). Lazy: see LAZY_NAMESPACES. */
export const sheetResources = { ar: arSheet, en: enSheet } as const satisfies Record<Locale, unknown>;
