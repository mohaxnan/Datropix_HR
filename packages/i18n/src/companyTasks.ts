import arCompanyTasks from '../locales/ar/companyTasks.json' with { type: 'json' };
import enCompanyTasks from '../locales/en/companyTasks.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `companyTasks` namespace (the company's own tasks, the tasks of an approval path, what a waiting request will open — T-0209). Lazy. */
export const companyTasksResources = { ar: arCompanyTasks, en: enCompanyTasks } as const satisfies Record<Locale, unknown>;
