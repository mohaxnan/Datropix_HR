import arTasks from '../locales/ar/tasks.json' with { type: 'json' };
import enTasks from '../locales/en/tasks.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `tasks` namespace (tasks list, board, task page, new task, Today tiles — spec 11). Lazy: see LAZY_NAMESPACES. */
export const tasksResources = { ar: arTasks, en: enTasks } as const satisfies Record<Locale, unknown>;
