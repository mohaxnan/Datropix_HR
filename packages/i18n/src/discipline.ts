import arDiscipline from '../locales/ar/discipline.json' with { type: 'json' };
import enDiscipline from '../locales/en/discipline.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `discipline` namespace (violations table, record a violation, violations list — T-0124 web). Lazy: see LAZY_NAMESPACES. */
export const disciplineResources = { ar: arDiscipline, en: enDiscipline } as const satisfies Record<Locale, unknown>;
