import type { ApiClient } from '@datropix/api-client';
import { ExternalLinkIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION } from '@/lib/permissions';
import { CUSTODY_PATHS } from '@/modules/custody/paths';
import { disciplineApi } from '@/modules/discipline/disciplineApi';
import { ViolationStatusBadge, usePenaltyLabel, useTypeName } from '@/modules/discipline/disciplineUi';
import { DISCIPLINE_PATHS } from '@/modules/discipline/paths';
import { leaveApi } from '@/modules/leave/leaveApi';
import { Days, LeaveStatusBadge, useLeaveTypes } from '@/modules/leave/leaveUi';
import { LOANS_PATHS } from '@/modules/loans/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import type { LineSource } from '../lineSource';
import type { PayrollRun, Payslip, PayslipSource } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type Fact, FactRows, SideDrawer } from './SideDrawer';
import { useRecordRights } from '../groupRights';
import { DayNote, useWorkingFacts } from './ViolationCards';

/** Where an amount that nobody typed comes from (T-0278 S3): its record, for who may read that record; nothing otherwise. */
export function SourceButtons({ run, payslip, code, source, whose, onLoans }: { run: PayrollRun; payslip: Payslip; code: string; source: LineSource; whose: ReactNode; /** Opens his loans over this drawer (T-0279 S2). */ onLoans?: () => void }) {
  const { t } = usePayrollTranslation();
  const { can } = useRecordRights();
  const [open, setOpen] = useState<PayslipSource | null>(null);
  // A violation has a card of its own in the drawer (`ViolationCards`).
  const records = (payslip.facts.sources ?? []).filter((one) => one.code === code && one.record_kind !== 'VIOLATION');
  const link = (key: string, href: string, label: string) => (
    <Button key={key} asChild variant="outline" className="max-md:h-11">
      <Link href={href}>{label}</Link>
    </Button>
  );
  const numbered = (label: string, index: number, count: number) => (count > 1 ? `${label} (${index + 1})` : label);
  const buttons = records.flatMap((record, index) => {
    const same = records.filter((one) => one.record_kind === record.record_kind);
    const label = numbered(t(`record.open.${record.record_kind}`), same.indexOf(record), same.length);
    const key = `${record.record_id}-${index}`;
    if (record.record_kind === 'LOAN') {
      if (!can(PERMISSION.loansRead)) return [];
      if (!onLoans) return [link(key, LOANS_PATHS.loan(record.record_id), label)];
      // One drawer holds all of them.
      return same[0] === record
        ? [
            <Button key={key} type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={onLoans}>
              {t('runLoans.title')}
            </Button>,
          ]
        : [];
    }
    if (record.record_kind === 'CUSTODY_CHARGE') return can(PERMISSION.custodyDamageManage) ? [link(key, CUSTODY_PATHS.damageCase(record.record_id), label)] : [];
    if (!can(PERMISSION.leaveRead)) return [];
    return [
      <Button key={key} type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(record)}>
        {label}
      </Button>,
    ];
  });
  if ((source === 'attendance' || source === 'sheet' || source === 'sheetAndEntered') && can(PERMISSION.timeAttendanceRead)) {
    for (const sheet of payslip.facts.attendance?.sheets ?? []) buttons.push(link(`${sheet.legal_entity_id}|${sheet.pay_group_id ?? ''}`, TIME_PATHS.sheet(sheet.legal_entity_id, run.month, sheet.pay_group_id), t('record.open.sheet')));
  }
  if ((source === 'contract' || source === 'component' || source === 'hold') && can(PERMISSION.employeeRead)) {
    buttons.push(link('pay', PEOPLE_PATHS.employeePay(payslip.employee_id), t('record.open.pay')));
  }
  if (buttons.length === 0) return null;
  return (
    <>
      <div className="flex flex-wrap gap-2">{buttons}</div>
      {open?.record_kind === 'LEAVE_REQUEST' ? <LeaveDrawer id={open.record_id} whose={whose} onClose={() => setOpen(null)} /> : null}
    </>
  );
}

/** One record, read when it is opened; its own page, when it has one, is a link under it. */
function RecordDrawer<T>({ title, whose, load, id, facts, more, href, onClose }: { title: string; whose: ReactNode; load: (client: ApiClient, id: string) => Promise<ClientResult<T>>; id: string; facts: (record: T) => Fact[]; /** Under the facts. */ more?: (record: T) => ReactNode; href?: string; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => load(client, id), [client, id]);
  return (
    <SideDrawer title={title} back onClose={onClose}>
      {whose}
      {state.status === 'loading' ? <LoadingState lines={4} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} /> : null}
      {state.status === 'ready' ? <FactRows facts={facts(state.data)} /> : null}
      {state.status === 'ready' ? more?.(state.data) : null}
      {state.status === 'ready' && href ? (
        <Button asChild variant="outline" className="max-md:h-11">
          <Link href={href}>
            {t('record.page')}
            <ExternalLinkIcon aria-hidden="true" />
          </Link>
        </Button>
      ) : null}
    </SideDrawer>
  );
}

export function ViolationDrawer({ record, whose, onClose }: { /** Its part of the payslip. */ record: PayslipSource; whose: ReactNode; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const penalty = usePenaltyLabel();
  const typeName = useTypeName();
  const working = useWorkingFacts();
  return (
    <RecordDrawer
      title={t('record.open.VIOLATION')}
      whose={whose}
      id={record.record_id}
      load={disciplineApi.get}
      href={DISCIPLINE_PATHS.violation(record.record_id)}
      onClose={onClose}
      facts={(violation) => [
        { label: t('record.violation'), value: typeName(violation) },
        { label: t('record.date'), value: dates.civil(violation.occurred_on) },
        { label: t('record.penalty'), value: penalty(violation.penalty) },
        ...working(violation, record),
        { label: t('record.status'), value: <ViolationStatusBadge status={violation.status} /> },
      ]}
      more={(violation) => <DayNote violation={violation} />}
    />
  );
}

function LeaveDrawer({ id, whose, onClose }: { id: string; whose: ReactNode; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const types = useLeaveTypes();
  return (
    <RecordDrawer
      title={t('record.open.LEAVE_REQUEST')}
      whose={whose}
      id={id}
      load={leaveApi.getRequest}
      onClose={onClose}
      facts={(leave) => [
        { label: t('record.leave'), value: types.name(leave.leave_type_code) },
        { label: t('record.from'), value: dates.civil(leave.start_date) },
        { label: t('record.to'), value: dates.civil(leave.end_date) },
        { label: t('record.days'), value: <Days x100={leave.days_x100} value={leave.days} /> },
        { label: t('record.status'), value: <LeaveStatusBadge status={leave.status} /> },
      ]}
    />
  );
}
