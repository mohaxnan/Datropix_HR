import {
  CalendarOffIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  CircleXIcon,
  ClockIcon,
  type LucideIcon,
  TreePalmIcon,
  TimerIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { Button } from '@/components/ui/button';
import { Select } from '@/components/ui/field';
import type { FieldControlProps } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { Badge, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { leaveApi } from '@/modules/leave/leaveApi';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { type DirectoryEmployee, useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { peopleApi } from '@/modules/people/peopleApi';
import { type BoardBucket, saudiTimeOf } from './timeModel';
import { timeApi } from './timeApi';
import type { AttendanceDay, CorrectionStatus, DayStatus, Shift } from './timeTypes';
import { useTimeTranslation } from './useTimeTranslation';

export const timeThClasses = 'px-4 py-3 text-start font-medium';
export const timeTdClasses = 'px-4 py-3 text-start align-top';

type Tone = 'info' | 'success' | 'warning' | 'danger' | 'muted';

const DAY_LOOK: Record<DayStatus, { tone: Tone; icon: LucideIcon }> = {
  PRESENT: { tone: 'success', icon: CircleCheckIcon },
  ABSENT: { tone: 'danger', icon: CircleXIcon },
  ON_LEAVE: { tone: 'info', icon: TreePalmIcon },
  WEEKEND: { tone: 'muted', icon: CalendarOffIcon },
  HOLIDAY: { tone: 'muted', icon: CalendarOffIcon },
  NOT_SCHEDULED: { tone: 'muted', icon: CircleMinusIcon },
  NOT_EMPLOYED: { tone: 'muted', icon: CircleMinusIcon },
};

/** A day status = icon shape + text (never colour alone). A late day reads "Late" with its own icon. */
export function DayStatusBadge({ day }: { day: Pick<AttendanceDay, 'status' | 'late_minutes'> & { exempt?: boolean | null } }) {
  const { t } = useTimeTranslation();
  // T-0144: a day exempt from punching is not judged (no late / absent / overtime).
  if (day.exempt) {
    return (
      <Badge tone="muted" icon={CircleMinusIcon}>
        {t('day.exempt')}
      </Badge>
    );
  }
  if (day.status === 'PRESENT' && day.late_minutes > 0) {
    return (
      <Badge tone="warning" icon={TimerIcon}>
        {t('day.late')}
      </Badge>
    );
  }
  const look = DAY_LOOK[day.status] ?? DAY_LOOK.NOT_SCHEDULED;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`day.${day.status}`)}
    </Badge>
  );
}

/** On a day exempt from attendance deductions (T-0284): something was found, and it costs him nothing. */
export function NoDeductionNote({ day }: { day: Pick<AttendanceDay, 'status' | 'late_minutes' | 'early_leave_minutes' | 'missing_punch' | 'deduction_exempt'> }) {
  const { t } = useTimeTranslation();
  const found = day.status === 'ABSENT' || day.late_minutes > 0 || day.early_leave_minutes > 0 || day.missing_punch;
  return day.deduction_exempt && found ? <span className="block text-xs text-muted-foreground">{t('day.noDeductions')}</span> : null;
}

export const BUCKET_LOOK: Record<BoardBucket, { tone: Tone; icon: LucideIcon }> = {
  onTime: { tone: 'success', icon: CircleCheckIcon },
  late: { tone: 'warning', icon: TimerIcon },
  absent: { tone: 'danger', icon: CircleXIcon },
  onLeave: { tone: 'info', icon: TreePalmIcon },
  off: { tone: 'muted', icon: CalendarOffIcon },
};

const CORRECTION_LOOK: Record<CorrectionStatus, { tone: Tone; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

export function CorrectionStatusBadge({ status }: { status: CorrectionStatus }) {
  const { t } = useTimeTranslation();
  const look = CORRECTION_LOOK[status] ?? CORRECTION_LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`correction.status.${status}`)}
    </Badge>
  );
}

/** A Saudi clock time (`08:05`), left-to-right inside Arabic text; "—" when missing. */
export function Clock({ instant }: { instant: string | null | undefined }) {
  if (!instant) return <span className="text-muted-foreground">—</span>;
  return <Ltr>{saudiTimeOf(instant)}</Ltr>;
}

/** "12 min" — or "—" for zero. */
export function Minutes({ value }: { value: number }) {
  const { t } = useTimeTranslation();
  if (!value) return <span className="text-muted-foreground">—</span>;
  return <span className="tabular-nums">{t('common.minutes', { n: value })}</span>;
}

/** "ساعتان و5 دقائق" / "2 hours 5 minutes". */
export function useDuration() {
  const { t } = useTimeTranslation();
  return (minutes: number): string => {
    const hours = Math.floor(minutes / 60);
    const rest = minutes % 60;
    if (hours === 0) return t('unit.minutes', { count: rest });
    const a = t('unit.hours', { count: hours });
    return rest === 0 ? a : t('unit.join', { a, b: t('unit.minutes', { count: rest }) });
  };
}

/** "08:00 – 10:00" as two clock times, so the order follows the language. */
export function ClockRange({ from, to }: { from: string; to: string }) {
  return (
    <span className="whitespace-nowrap">
      <Clock instant={from} /> – <Clock instant={to} />
    </span>
  );
}

/** The company's shifts + an id → name lookup. Failure leaves "—". */
export function useShifts() {
  const client = useApiClient();
  const pick = usePick();
  const shifts = useApiLoad(() => timeApi.listShifts(client), [client]);
  const list: Shift[] = shifts.state.status === 'ready' ? shifts.state.data.items : [];
  const name = (id: string | null | undefined): string => {
    const shift = list.find((candidate) => candidate.id === id);
    return shift ? pick(shift.name_ar, shift.name_en) : '—';
  };
  return { shifts, list, name };
}

/** The employee the signed-in user is linked to (the leave module answers it; null = not linked). */
export function useMyEmployee() {
  const client = useApiClient();
  return useApiLoad(() => leaveApi.me(client), [client]);
}

/**
 * Employees for pickers and name lookups: the company list, or the caller's own team when he may not read
 * the company list (T-0141, UAT L7/L16; see people/employeeDirectory).
 */
export function useEmployeeDirectory({ activeOnly = false }: { activeOnly?: boolean } = {}) {
  const pick = usePick();
  const people = useVisibleEmployees({ activeOnly });
  const list: DirectoryEmployee[] = people.state.status === 'ready' ? people.state.data.items : [];
  const byId = new Map(list.map((employee) => [employee.id, employee]));
  const name = (id: string): string => {
    const employee = byId.get(id);
    return employee ? pick(employee.full_name_ar, employee.full_name_en) : '';
  };
  return { people, list, byId, name, truncated: people.state.status === 'ready' && people.state.data.truncated };
}

const NOBODY: ClientResult<null> = { data: null, response: new Response() };

/** The name of somebody else, from the list the pickers use or his own record; '' until it is known. */
export function usePersonName(id: string, isMe: boolean): { name: string; failed: boolean } {
  const client = useApiClient();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const known = directory.name(id);
  const ask = !isMe && !known && directory.people.state.status !== 'loading';
  const person = useApiLoad(() => (ask ? peopleApi.getEmployee(client, id) : Promise.resolve(NOBODY)), [client, id, ask]);
  const read = person.state.status === 'ready' && person.state.data ? pick(person.state.data.full_name_ar, person.state.data.full_name_en) : '';
  return { name: known || read, failed: ask && person.state.status === 'failed' };
}

/** An employee `<select>` (name · code). */
export function EmployeeSelect({
  control,
  employees,
  value,
  onChange,
  placeholder,
  name = 'employee_id',
  disabled,
}: {
  control: FieldControlProps;
  disabled?: boolean;
  employees: readonly DirectoryEmployee[];
  value: string;
  onChange: (id: string) => void;
  placeholder: string;
  name?: string;
}) {
  const pick = usePick();
  return (
    <Select {...control} name={name} disabled={disabled} value={value} onChange={(event) => onChange(event.target.value)}>
      <option value="">{placeholder}</option>
      {employees.map((employee) => (
        <option key={employee.id} value={employee.id}>
          {pick(employee.full_name_ar, employee.full_name_en)} · {employee.employee_code}
        </option>
      ))}
    </Select>
  );
}

/** "December 2026" in the active language (Gregorian; Western digits). */
export function useMonthLabel() {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  return (month: string) =>
    new Intl.DateTimeFormat(locale === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB-u-ca-gregory', {
      month: 'long',
      year: 'numeric',
      timeZone: 'UTC',
    }).format(new Date(`${month}-01T00:00:00Z`));
}

/** Previous / next month, back to this month. Never past the current month (no future attendance). */
export function MonthNav({ month, today, last, onChange }: { month: string; today: string; /** The latest month that can be shown; this one when left out. */ last?: string; onChange: (month: string) => void }) {
  const { t } = useTimeTranslation();
  const label = useMonthLabel();
  const current = monthOf(today);
  return (
    <div className="mb-4 flex flex-wrap items-center gap-2">
      <Button type="button" variant="outline" size="sm" onClick={() => onChange(shiftMonth(month, -1))}>
        <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
        {t('month.prev')}
      </Button>
      <h2 className="min-w-40 text-center text-base font-semibold" aria-live="polite">
        {label(month)}
      </h2>
      <Button type="button" variant="outline" size="sm" disabled={month >= (last ?? current)} onClick={() => onChange(shiftMonth(month, 1))}>
        {t('month.next')}
        <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
      {month !== current ? (
        <Button type="button" variant="ghost" size="sm" onClick={() => onChange(current)}>
          {t('month.this')}
        </Button>
      ) : null}
    </div>
  );
}
