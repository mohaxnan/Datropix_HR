import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { tasksResources } from '@datropix/i18n/tasks';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `tasks` strings to an i18next instance once (they ship with the tasks screens, not the shell). */
export function registerTasksStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'tasks')) i18n.addResourceBundle(locale, 'tasks', tasksResources[locale]);
  }
}

/** `useTranslation('tasks')` for the tasks screens: makes sure the strings are there first. */
export function useTasksTranslation() {
  const { i18n } = useTranslation();
  registerTasksStrings(i18n);
  return useTranslation('tasks');
}
