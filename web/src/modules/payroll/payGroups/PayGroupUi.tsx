import { UsersIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { badgeVariants } from '@/components/ui/badge';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { PayrollRun } from '../payrollTypes';
import type { useLegalEntities } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, showsRunGroup } from './payGroupsModel';

const NONE: readonly PayGroup[] = [];

/**
 * The pay groups of the company, or of one legal entity (`payroll.run.read`). A failure leaves the list empty: the
 * runs then show no group and offer no choice, as for a company with default groups only.
 */
export function usePayGroups(legalEntityId?: string | null) {
  const client = useApiClient();
  const load = useApiLoad(() => payGroupsApi.list(client, legalEntityId), [client, legalEntityId]);
  return { load, groups: load.state.status === 'ready' ? load.state.data.items : NONE };
}

/** The name of a group in the reader's language (the Arabic one where no English name was written). */
export function useGroupName() {
  const pick = usePick();
  return (group: { name_ar: string; name_en?: string | null }): string => pick(group.name_ar, group.name_en ?? '');
}

/** The riyal at the end of a line: flag and code for the eye, its name for a screen reader. */
export function Riyal() {
  const { t } = usePayrollTranslation();
  return (
    <span className="flex items-center gap-1.5 font-semibold">
      <span className="sr-only">{t('paySettings.currency.SAR')}</span>
      <span aria-hidden="true">{'\u{1F1F8}\u{1F1E6}'}</span>
      <span aria-hidden="true" dir="ltr">
        {'SAR'}
      </span>
    </span>
  );
}

/** A day of a month in words, without the year: "31 December". */
export function useDayLabel(): (date: string) => string {
  const { i18n } = useTranslation();
  const format = new Intl.DateTimeFormat(currentLocale(i18n) === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', { day: 'numeric', month: 'long', timeZone: 'UTC' });
  return (date) => format.format(new Date(`${date}T00:00:00Z`));
}

/** Whose run it is: its legal entity, or its pay group for who may not read the legal entities. */
export function useRunOwner(entities: ReturnType<typeof useLegalEntities>) {
  const groupName = useGroupName();
  return (run: Pick<PayrollRun, 'legal_entity_id' | 'pay_group'>): string =>
    run.pay_group && !entities.list.some(({ id }) => id === run.legal_entity_id) ? groupName(run.pay_group) : entities.name(run.legal_entity_id);
}

/**
 * The pay group beside a run's status, on the run and in the list (icon + text, never colour alone). Not shown
 * while the legal entity has its default group only: such a company sees its runs as before.
 */
export function PayGroupBadge({ run, groups }: { run: Pick<PayrollRun, 'legal_entity_id' | 'pay_group'>; groups: readonly PayGroup[] }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  if (!showsRunGroup(run, groups)) return null;
  return (
    <span className={badgeVariants({ className: 'max-w-full' })}>
      <UsersIcon className="size-3.5 shrink-0" aria-hidden="true" />
      <span className="sr-only">{t('groups.badge')}: </span>
      <bdi className="max-w-48 truncate">{groupName(run.pay_group)}</bdi>
    </span>
  );
}

export const isNobodyToPay = (run: Pick<PayrollRun, 'nobody_to_pay'>): boolean => run.nobody_to_pay === true;

/** On the page of a run that pays nobody: why, and that it is still sent and locked so that the next month opens. */
export function NobodyToPayNote({ run }: { run: Pick<PayrollRun, 'nobody_to_pay' | 'status'> }) {
  const { t } = usePayrollTranslation();
  if (!isNobodyToPay(run)) return null;
  return (
    <InlineMessage tone="info" role="status" className="mb-4">
      <p className="font-semibold">{t('groups.nobody.title')}</p>
      <p>{t(run.status === 'LOCKED' ? 'groups.nobody.locked' : 'groups.nobody.open')}</p>
    </InlineMessage>
  );
}
