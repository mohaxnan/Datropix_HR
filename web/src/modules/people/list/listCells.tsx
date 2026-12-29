import { CircleCheckIcon, CircleMinusIcon, ClockIcon, HourglassIcon, type LucideIcon, SparklesIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useValueWords } from '../fields/EmployeeFieldsTab';
import { type CustomField, fieldIdOf, isFieldColumn, valueText } from '../fields/fieldsModel';
import type { EmploymentState, ShownColumn } from '../listModel';
import { nationalityName } from '../nationalities';
import type { EmployeeSummary } from '../peopleTypes';
import { EmployeeStatusBadge, Ltr, useBilingual } from '../peopleUi';
import type { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';

// The cells of the employee list (T-0210, T-0243 W1/W2): one per column, text or badge; null = not recorded.

/** NEW, PROBATION, NOTICE in this order; "at work" only when nothing else stands on it. */
const STATE_ORDER: readonly EmploymentState[] = ['NEW', 'PROBATION', 'NOTICE', 'TERMINATED'];
const STATE_LOOK: Record<EmploymentState, { tone: string; icon: LucideIcon }> = {
  ACTIVE: { tone: 'border-success-border bg-success-bg text-success-fg', icon: CircleCheckIcon },
  NEW: { tone: 'border-info-border bg-info-bg text-info-fg', icon: SparklesIcon },
  PROBATION: { tone: 'border-warning-border bg-warning-bg text-warning-fg', icon: HourglassIcon },
  NOTICE: { tone: 'border-2 border-warning-border bg-warning-bg text-warning-fg', icon: ClockIcon },
  TERMINATED: { tone: 'border-border bg-muted text-muted-foreground', icon: CircleMinusIcon },
};

/** The states of today as badges: the text is always there, the colour and the icon shape only add to it. */
export function EmploymentStateBadges({ states }: { states: readonly EmploymentState[] }) {
  const { t } = usePeopleTranslation();
  const shown = STATE_ORDER.filter((state) => states.includes(state));
  const list = shown.length > 0 ? shown : states.includes('ACTIVE') ? (['ACTIVE'] as const) : [];
  if (list.length === 0) return null;
  return (
    <span className="flex flex-wrap gap-1">
      {list.map((state) => {
        const { tone, icon: Icon } = STATE_LOOK[state];
        return (
          <span key={state} className={cn('inline-flex items-center gap-1.5 whitespace-nowrap rounded-badge border px-2 py-0.5 text-xs font-medium', tone)}>
            <Icon className="size-3.5" aria-hidden="true" />
            {t(`list.state.${state}`)}
          </span>
        );
      })}
    </span>
  );
}

const day = (format: (value: string) => string, value: string | null | undefined) =>
  value ? <span className="whitespace-nowrap">{format(value)}</span> : null;

/** One cell of a row as text or badge; null = not recorded. */
export function useCell(lookups: ReturnType<typeof usePeopleLookups>, fields: readonly CustomField[]) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const words = useValueWords();
  const { pick, locale } = useBilingual();
  const name = (ar: string | null | undefined, en: string | null | undefined) => (ar || en ? pick(ar || en!, en || ar!) : null);
  return (employee: EmployeeSummary, column: ShownColumn): ReactNode => {
    if (isFieldColumn(column)) {
      const id = fieldIdOf(column);
      const field = fields.find((one) => one.id === id);
      const value = employee.custom_values?.find((one) => one.field_id === id)?.value;
      const text = field ? valueText(field, value, words) : null;
      return text === null ? null : field?.field_type === 'NUMBER' ? <Ltr>{text}</Ltr> : <bdi>{text}</bdi>;
    }
    switch (column) {
      case 'EMPLOYEE_CODE':
        return (
          <span className="whitespace-nowrap">
            <Ltr>{employee.employee_code}</Ltr>
          </span>
        );
      case 'POSITION':
        return name(employee.position_title_ar, employee.position_title_en);
      case 'ORG_UNIT':
        return name(employee.org_unit_name_ar, employee.org_unit_name_en);
      case 'LEGAL_ENTITY': {
        const entity = lookups.entity(employee.legal_entity_id);
        return entity ? pick(entity.name_ar, entity.name_en) : null;
      }
      case 'MANAGER':
        return name(employee.manager_name_ar, employee.manager_name_en);
      case 'WORK_LOCATION':
        return name(employee.work_location_name_ar, employee.work_location_name_en);
      case 'BUSINESS_UNIT':
        return name(employee.business_unit_name_ar, employee.business_unit_name_en);
      case 'GRADE':
        return name(employee.grade_name_ar, employee.grade_name_en);
      case 'AREA':
        return name(employee.area_name_ar, employee.area_name_en);
      case 'NATIONALITY':
        return nationalityName(employee.nationality, locale);
      case 'GENDER':
        return t(`gender.${employee.gender}`);
      case 'HIRE_DATE':
        return day(dates.civil, employee.hire_date);
      case 'END_DATE':
        return day(dates.civil, employee.end_date);
      case 'CONTRACT_TYPE':
        return employee.contract_type ? t(`contractType.${employee.contract_type}`) : null;
      case 'CONTRACT_END':
        return day(dates.civil, employee.contract_end_date);
      case 'WORK_EMAIL':
        return employee.work_email ? <bdi dir="ltr">{employee.work_email}</bdi> : null;
      case 'STATUS':
        return <EmployeeStatusBadge status={employee.status} />;
      case 'EMPLOYMENT_STATES':
        return <EmploymentStateBadges states={employee.employment_states ?? []} />;
      case 'PROBATION_END':
        return day(dates.civil, employee.probation_end_date);
      case 'ID_EXPIRY':
        return day(dates.civil, employee.id_expiry_date);
      case 'PASSPORT_EXPIRY':
        return day(dates.civil, employee.passport_expiry_date);
      case 'PAYMENT_DETAILS':
        return employee.has_iban === undefined ? null : t(`list.cell.iban.${employee.has_iban ? 'PRESENT' : 'MISSING'}`);
      case 'USER_ACCOUNT':
        return employee.has_user_account === undefined ? null : t(`list.cell.account.${employee.has_user_account ? 'LINKED' : 'NONE'}`);
      case 'MOBILE':
        return employee.mobile ? <Ltr>{employee.mobile}</Ltr> : null;
      case 'PERSONAL_EMAIL':
        return employee.personal_email ? <bdi dir="ltr">{employee.personal_email}</bdi> : null;
      case 'BIRTH_DATE':
        // A recorded date (D5): the original calendar is kept, shown as the employee file shows it.
        return employee.birth_date ? <span className="whitespace-nowrap">{dates.recorded(employee.birth_date)}</span> : null;
      case 'ID_NUMBER':
        return employee.id_number ? <Ltr>{employee.id_number}</Ltr> : null;
      case 'PASSPORT_NUMBER':
        return employee.passport_number ? <Ltr>{employee.passport_number}</Ltr> : null;
      case 'LEAVING_REASON':
        return employee.leaving_reason ? <bdi>{employee.leaving_reason}</bdi> : null;
    }
  };
}
