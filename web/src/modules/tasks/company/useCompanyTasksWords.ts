import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { companyTasksResources } from '@datropix/i18n/company-tasks';
import { useTranslation } from 'react-i18next';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useTitleText } from '../admin/useRuleLookups';
import { useMemberText, useRoleName } from '../tasksUi';
import { useTasksTranslation } from '../useTasksTranslation';
import { type CompanyTask, type CompanyTaskModule, type TaskDoer, isUnassigned } from './companyTasks';

/** The words of the company's tasks: a file of their own, loaded with the screens that use them. */
export function useCompanyTasksTranslation() {
  const { i18n } = useTranslation();
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'companyTasks')) i18n.addResourceBundle(locale, 'companyTasks', companyTasksResources[locale]);
  }
  return useTranslation('companyTasks');
}

export function useCompanyTasksWords() {
  const { t, i18n } = useCompanyTasksTranslation();
  const { t: ofTasks } = useTasksTranslation();
  const pick = usePick();
  const title = useTitleText();
  const member = useMemberText();
  const role = useRoleName();

  return {
    t,
    name: (task: Pick<CompanyTask, 'name_ar' | 'name_en'>): string => title(pick(task.name_ar, task.name_en)),
    module: (module: CompanyTaskModule): string => (i18n.exists(`module.${module}`, { ns: 'companyTasks' }) ? t(`module.${module}`) : module),
    due: (days: number): string => (days === 0 ? t('due_same') : t('due', { count: days })),
    /** Who does it: a name, a role, or what he is to the request while nobody is known. */
    doer: (doer: TaskDoer): string => {
      if (isUnassigned(doer)) return t('unassigned');
      if (doer.role) return ofTasks('people.pool', { role: role(doer.role) });
      return doer.person ? member(doer.person) : ofTasks(`rule.who.${doer.kind}`);
    },
    /** For a reader without the right to manage tasks: who gets the task, never that somebody is missing or why. */
    receiver: (doer: TaskDoer): string | null => {
      const target = doer.missing ? (doer.stand_in ?? doer.role) : null;
      return target ? ofTasks('people.pool', { role: role(target) }) : doer.missing ? t('coming.doer_later') : null;
    },
    /** Nobody would do it today, and who gets it instead. */
    missing: (doer: TaskDoer): string | null => {
      if (!doer.missing) return null;
      if (doer.kind === 'ROLE' && !doer.stand_in) return t('missing.role');
      const who = isUnassigned(doer) ? 'unassigned' : doer.person ? 'person' : 'nobody';
      return doer.stand_in ? t(`missing.${who}_role`, { role: role(doer.stand_in) }) : t(`missing.${who}`);
    },
    error: (code?: string): string | undefined => (code ? t(i18n.exists(`error.${code}`, { ns: 'companyTasks' }) ? `error.${code}` : 'error.other', { skipInterpolation: true }) : undefined),
  };
}
