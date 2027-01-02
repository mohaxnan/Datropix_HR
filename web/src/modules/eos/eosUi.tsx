import { CircleCheckIcon, CircleMinusIcon, ClockIcon, FileEditIcon, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { formatDaysX100 } from '@/modules/leave/leaveModel';
import { useCustodyTranslation } from '@/modules/custody/useCustodyTranslation';
import { formatSar } from '@/modules/payroll/payrollModel';
import { articleOf, formatYears, fractionKey, rateBp, shownWarnings, wagePartsOf, yearsX1000 } from './eosModel';
import type { Settlement, SettlementStatus, SettlementWagePart } from './eosTypes';
import { RequestOf } from './adjust/UnpaidRequests';
import { entriesOf, partOf, isOutside } from './adjust/adjustModel';
import { TRIPS_PATHS } from '@/modules/trips/paths';
import { mayOpenTrips } from '@/modules/trips/ways';
import { SHEET_WARNINGS } from './attendance/attendanceModel';
import { LateLeave, OpenDifferences, OpenSheets, UnpaidNote } from './attendance/OpenAttendance';
import { useDuration } from '@/modules/time/timeUi';
import { DIFFERENCE_WARNINGS, outsideOf, takenOf } from './differences/differencesModel';
import { useCause } from './differences/useCause';
import { MONTH_WARNINGS } from './months/monthsModel';
import { SalaryElsewhere, SalaryPaper } from './salary/SalaryLines';
import { OpenLeavesNote } from './leaves/OpenLeaves';
import { SALARY_WARNINGS } from './salary/salaryModel';
import { RulesBelowLaw } from './RulesBelowLaw';
import { useEosTranslation } from './useEosTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/** An amount in SAR from halalas, kept left-to-right inside Arabic text; `unit` adds "ر.س" / "SAR". */
export function Money({ halalas, unit = false, negative = false }: { halalas: number; unit?: boolean; negative?: boolean }) {
  const { t } = useEosTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(negative ? -halalas : halalas)}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

const STATUS_LOOK: Record<SettlementStatus, { tone: 'muted' | 'info' | 'success'; icon: LucideIcon }> = {
  DRAFT: { tone: 'muted', icon: FileEditIcon },
  PENDING_APPROVAL: { tone: 'info', icon: ClockIcon },
  CONFIRMED: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Settlement status = icon shape + text (never colour alone). */
export function SettlementStatusBadge({ status }: { status: SettlementStatus }) {
  const { t } = useEosTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.DRAFT;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/** "6 سنوات، 3 أشهر، 12 يومًا" (parts with zero are left out). */
export function useServiceText() {
  const { t } = useEosTranslation();
  return (service: Settlement['service']) => {
    const parts = [
      service.years ? t('service.years', { count: service.years }) : null,
      service.months ? t('service.months', { count: service.months }) : null,
      service.days ? t('service.days', { count: service.days }) : null,
    ].filter(Boolean);
    return parts.length ? parts.join(t('service.and')) : t('service.none');
  };
}

function Row({ label, children, strong = false }: { label: ReactNode; children: ReactNode; strong?: boolean }) {
  return (
    <div className={`flex items-baseline justify-between gap-4 py-1.5 ${strong ? 'font-semibold' : ''}`}>
      <dt className={strong ? undefined : 'text-muted-foreground'}>{label}</dt>
      <dd className="text-end">{children}</dd>
    </div>
  );
}

/** The name of a part of the wage: of the contract ours, of an allowance as it was when calculated. */
function usePartName() {
  const { t } = useEosTranslation();
  const pick = usePick();
  return ({ code, name_ar, name_en }: SettlementWagePart) => pick(name_ar ?? '', name_en ?? '') || t(`wagePart.${code}`, { defaultValue: t('wagePart.unnamed') });
}

/** An amount set by hand: what was calculated and the difference, so that the rows still add up to the net. */
function EditedRows({ calculated, paid, days }: { calculated: number; paid: number; days?: string }) {
  const { t } = useEosTranslation();
  return (
    <>
      <Row label={days === undefined ? t('breakdown.awardCalculated') : t('breakdown.leaveCalculated', { days })}>
        <Money halalas={calculated} />
      </Row>
      <Row label={t('breakdown.setByHand')}>
        <Money halalas={paid - calculated} />
      </Row>
    </>
  );
}

const PERIOD_CODES = ['EOS_FIRST_PERIOD', 'EOS_LATER_PERIOD'];

/**
 * The whole calculation: service, wage base, the award by period (years with fractions), the share
 * by article, leave encashment, loans deducted, net. Used on the settlement page and in print
 * (`print` hides the warnings).
 */
export function EosBreakdown({ settlement, hireDate, print = false }: { settlement: Settlement; hireDate?: string | null; print?: boolean }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const serviceText = useServiceText();
  const { can } = usePermissions();
  const s = settlement;
  const periods = s.lines.filter((line) => PERIOD_CODES.includes(line.code));
  const share = fractionKey(s.award_fraction);
  const negative = s.net_amount < 0;
  const partName = usePartName();
  const wage = wagePartsOf(s);
  // Those about the last days, earlier months and the last salary stand on their own cards.
  const warnings = shownWarnings(s).filter((code) => !SHEET_WARNINGS.includes(code) && !MONTH_WARNINGS.includes(code) && !DIFFERENCE_WARNINGS.includes(code) && !SALARY_WARNINGS.includes(code));
  const custody = useCustodyTranslation();
  const pick = usePick();
  const cause = useCause();
  const duration = useDuration();
  const outside = s.status === 'CANCELLED' ? [] : outsideOf(s);
  const award = partOf(s, 'AWARD');
  const leave = partOf(s, 'LEAVE');
  // The additions, then the deductions, each in the order they were added.
  const entries = [...entriesOf(s)].sort((a, b) => Number(a.kind === 'DEDUCTION') - Number(b.kind === 'DEDUCTION'));
  const charged = s.custody.filter((item) => item.charge !== null);
  const waivedCount = s.custody.length - charged.length;
  // What a formula of the pay group gives above the company's rules (T-0290 S-B): a part of the calculated amount.
  const byFormula = (code: string) =>
    s.lines.filter((line) => line.code === code).map((line) => (
      <Row key={code} label={t(`line.${code}`)}>
        <Money halalas={line.amount} />
      </Row>
    ));

  return (
    <div className="flex flex-col gap-6 text-sm">
      <section aria-labelledby="eos-service" className="break-inside-avoid">
        <h2 id="eos-service" className="mb-2 text-base font-semibold">{t('breakdown.service')}</h2>
        <dl className="divide-y divide-border">
          {hireDate ? <Row label={t('breakdown.start')}>{dates.civil(hireDate)}</Row> : null}
          <Row label={t('breakdown.end')}>{dates.civil(s.last_working_day)}</Row>
          <Row label={t('breakdown.length')}>
            {serviceText(s.service)} <span className="text-muted-foreground">({t('breakdown.totalDays', { n: s.service_days })})</span>
          </Row>
          <Row label={t('breakdown.reason')}>
            {t(`type.${s.termination_type}`)} — {t(`article.${articleOf(s.termination_type)}`)}
          </Row>
          <Row label={t('breakdown.wage')}>
            <Money halalas={s.wage_base} unit />
          </Row>
          {wage?.award.map((part, index) => (
            <Row
              key={`${part.code}-${index}`}
              label={
                <span className="block ps-4">
                  {partName(part)}
                  {part.formula_stopped ? (
                    <span className="block text-xs">{t('wagePart.stopped')}</span>
                  ) : part.byFormula ? (
                    <span className="block text-xs">
                      {t('wagePart.byFormula')} <Money halalas={part.entered} unit />
                    </span>
                  ) : null}
                </span>
              }
            >
              <Money halalas={part.amount} />
            </Row>
          ))}
        </dl>
      </section>

      <section aria-labelledby="eos-award" className="break-inside-avoid">
        <h2 id="eos-award" className="mb-2 text-base font-semibold">{t('breakdown.award')}</h2>
        <div className="relative overflow-x-auto">
          <table className="w-full">
            <caption className="sr-only">{t('breakdown.awardCaption')}</caption>
            <thead className="border-b border-border text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('col.tier')}</th>
                <th scope="col" className={moneyClasses}>{t('col.years')}</th>
                <th scope="col" className={thClasses}>{t('col.rate')}</th>
                <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
              </tr>
            </thead>
            <tbody>
              {periods.map((line) => {
                const bp = rateBp(line.rate);
                return (
                  <tr key={line.code} className="border-b border-border">
                    <th scope="row" className={`${thClasses} font-normal`}>
                      {t(`line.${line.code}`)}
                      <span className="block text-xs text-muted-foreground">{t('breakdown.daysN', { n: line.quantity ?? 0 })}</span>
                    </th>
                    <td className={moneyClasses}>
                      <bdi dir="ltr">{formatYears(yearsX1000(line.quantity ?? 0))}</bdi>
                    </td>
                    <td className={tdClasses}>
                      {bp === 5_000 ? t('rate.half') : bp === 10_000 ? t('rate.full') : bp !== null ? t('rate.bp', { pct: (bp / 100).toFixed(0) }) : '—'}
                    </td>
                    <td className={moneyClasses}><Money halalas={line.amount} /></td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <dl className="mt-2 divide-y divide-border">
          <Row label={t('breakdown.fullAward')}><Money halalas={s.full_award} /></Row>
          <Row label={t('breakdown.share')}>
            {share === 'OTHER' ? <bdi dir="ltr">{s.award_fraction}</bdi> : t(`share.${share}`)}
          </Row>
          {byFormula('AWARD_BY_FORMULA')}
          {award.edit ? <EditedRows calculated={award.calculated} paid={award.paid} /> : null}
          <Row label={t(award.edit ? 'breakdown.awardSet' : 'breakdown.awardDue')} strong><Money halalas={s.award_amount} unit /></Row>
        </dl>
      </section>

      <section aria-labelledby="eos-other" className="break-inside-avoid">
        <h2 id="eos-other" className="mb-2 text-base font-semibold">{t('breakdown.others')}</h2>
        <dl className="divide-y divide-border">
          {byFormula('LEAVE_BY_FORMULA')}
          {leave.edit ? <EditedRows calculated={leave.calculated} paid={leave.paid} days={formatDaysX100(s.leave_days_x100)} /> : null}
          <Row label={t(leave.edit ? 'breakdown.leaveSet' : 'breakdown.leave', { days: formatDaysX100(s.leave_days_x100) })}>
            <Money halalas={s.leave_encashment} />
          </Row>
          {wage?.otherLeaveWage && s.leave_days_x100 > 0 ? (
            <Row
              label={
                <span className="block ps-4">
                  {t('breakdown.leaveWage')}
                  <span className="block text-xs">{wage.otherLeaveWage.parts.map(partName).join(t('service.and'))}</span>
                </span>
              }
            >
              <Money halalas={wage.otherLeaveWage.amount} />
            </Row>
          ) : null}
          {s.notice_pay ? (
            <Row label={t('breakdown.noticePay')}>
              <Money halalas={s.notice_pay} />
            </Row>
          ) : null}
          {s.compensation ? (
            <Row label={t('breakdown.compensation')}>
              <Money halalas={s.compensation} />
            </Row>
          ) : null}
          {s.notice_owed ? (
            <Row label={t('breakdown.noticeOwed')}>
              <Money halalas={s.notice_owed} negative />
            </Row>
          ) : null}
          {([['salaryToPay', s.salary_to_pay, 1], ['salaryToTake', s.salary_to_take, -1]] as const).map(([word, sum, sign]) =>
            sum ? (
              <Row
                key={word}
                label={
                  <>
                    {t(`breakdown.${word}`)}
                    <SalaryPaper settlement={s} sign={sign} />
                  </>
                }
              >
                <Money halalas={sum} negative={sign < 0} />
              </Row>
            ) : null,
          )}
          {s.status !== 'CANCELLED' ? <SalaryElsewhere settlement={s} /> : null}
          {entries.filter((entry) => !isOutside(entry)).map((entry) => (
            <Row
              key={entry.id}
              label={
                <>
                  {pick(entry.name_ar, entry.name_en ?? '')}
                  <RequestOf entry={entry} />
                  {entry.note ? <span className="block text-xs break-words">{entry.note}</span> : null}
                </>
              }
            >
              <Money halalas={entry.amount} negative={entry.kind === 'DEDUCTION'} />
            </Row>
          ))}
          {([['attendanceToPay', s.attendance_to_pay, 1], ['attendanceToTake', s.attendance_to_take, -1]] as const).map(([word, sum, sign]) =>
            sum ? (
              <Row
                key={word}
                label={
                  <>
                    {t(`breakdown.${word}`)}
                    {/* He signs it: each day stands there with its cause and amount. */}
                    {takenOf(s)
                      .filter(({ amount }) => (amount ?? 0) * sign > 0)
                      .map((line) => (
                        <span key={line.difference_id} className="block ps-4 text-xs">
                          {dates.civil(line.work_date)} · {cause(line)}: <Money halalas={Math.abs(line.amount ?? 0)} />
                        </span>
                      ))}
                  </>
                }
              >
                <Money halalas={sum} negative={sign < 0} />
              </Row>
            ) : null,
          )}
          <Row label={t('breakdown.loans')}>
            {s.loan_deduction > 0 ? <Money halalas={s.loan_deduction} negative /> : t('breakdown.noLoans')}
          </Row>
          {s.loans_in_payroll > 0 ? (
            <Row label={t('breakdown.loansInPayroll')}>
              <Money halalas={s.loans_in_payroll} />
            </Row>
          ) : null}
          {s.custody_deduction > 0 ? (
            <Row label={t('breakdown.custody')}>
              <Money halalas={s.custody_deduction} negative />
            </Row>
          ) : null}
          {charged.map((item) => (
            <Row
              key={item.assignment_id}
              label={
                <span className="ps-4">
                  {custody.t(`category.${item.category}`, { defaultValue: item.category })} <bdi dir="ltr" className="font-mono">{item.asset_code}</bdi>
                </span>
              }
            >
              <Money halalas={item.charge ?? 0} negative />
            </Row>
          ))}
          {waivedCount > 0 && s.custody_override_reason ? (
            <Row label={t('breakdown.custodyWaived', { n: waivedCount })}>{t('breakdown.custodyWaivedValue')}</Row>
          ) : null}
        </dl>
      </section>

      {entries.some(isOutside) && s.status !== 'CANCELLED' ? (
        <section aria-labelledby="eos-by-hand" className="break-inside-avoid">
          <h2 id="eos-by-hand" className="mb-2 text-base font-semibold">{t('breakdown.byHand')}</h2>
          <p className="mb-1 text-muted-foreground">{t('breakdown.byHandHint')}</p>
          <dl className="divide-y divide-border">
            {entries.filter(isOutside).map((entry) => (
              <Row
                key={entry.id}
                label={
                  <>
                    {pick(entry.name_ar, entry.name_en ?? '')}
                    <RequestOf entry={entry} />
                    {entry.note ? <span className="block text-xs break-words">{entry.note}</span> : null}
                  </>
                }
              >
                <Money halalas={entry.amount} unit />
              </Row>
            ))}
          </dl>
        </section>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-2 rounded-card bg-muted p-4 break-inside-avoid">
        <span className="text-base font-semibold">{negative ? t('breakdown.owes') : t('breakdown.total')}</span>
        <span className="text-xl font-bold">
          <Money halalas={Math.abs(s.net_amount)} unit />
        </span>
      </div>
      {outside.length > 0 ? (
        <section aria-labelledby="eos-outside" className="break-inside-avoid">
          <h2 id="eos-outside" className="mb-1 text-base font-semibold">{t('breakdown.outside')}</h2>
          <p className="mb-2 text-muted-foreground">{t('breakdown.outsideHint')}</p>
          <dl className="divide-y divide-border">
            {outside.map(({ line, amount, byHand, waiting }) => (
              <Row
                key={line.difference_id}
                label={
                  <>
                    {dates.civil(line.work_date)} · {cause(line)}
                    {waiting > 0 ? <span className="block text-xs">{t('differences.waiting', { time: duration(waiting) })}</span> : null}
                    {byHand > 0 ? (
                      <span className="block text-xs">
                        {t('openAttendance.handToPay')} <Money halalas={byHand} unit />
                      </span>
                    ) : null}
                  </>
                }
              >
                {amount === null ? t('breakdown.outsideUnknown') : amount > 0 ? <Money halalas={amount} unit /> : null}
              </Row>
            ))}
          </dl>
        </section>
      ) : null}
      {!print && warnings.length > 0 ? (
        <InlineMessage tone="warning" className="print:hidden">
          <ul className="list-disc ps-5">
            {warnings.map((warning) => (
              <li key={warning}>
                {/* The server keeps this warning after HR confirmed both amounts: then it blocks nothing any more. */}
                {warning === 'RULES_BELOW_LAW' ? (
                  <RulesBelowLaw settlement={s} />
                ) : warning === 'NOTICE_AND_COMPENSATION_BOTH' && s.notice_and_compensation_confirmed
                  ? t('exitLines.bothConfirmed')
                  : warning === 'WAGE_CHANGED' && s.status === 'PENDING_APPROVAL'
                    ? t('warning.wageChangedSent')
                    : warning === 'LEAVE_BALANCE_CHANGED' && s.status === 'PENDING_APPROVAL'
                      ? t('warning.leaveBalanceSent')
                    : warning === 'RULES_CORRECTED' && s.status === 'PENDING_APPROVAL'
                      ? t('warning.rulesCorrectedSent')
                    : warning === 'ATTENDANCE_DIFFERENCES_OPEN' && !s.attendance_differences
                      ? // Kept from the last calculation: once it is paid, and right after a change, nobody looked whether they are still open.
                        t('warning.differencesAfterConfirmed')
                    : warning === 'ATTENDANCE_DIFFERENCES_OPEN' && (s.status === 'CONFIRMED' || s.status === 'CANCELLED')
                      ? t('warning.differencesNow')
                      : t(`warning.${warning}`, { defaultValue: warning })}
                {/* Who may act for approvers hands the step to another person there. */}
                {warning === 'NO_FREE_APPROVER' && s.approval_request_id ? (
                  <>
                    {' '}
                    <Link href={`/requests/${s.approval_request_id}`} className="font-medium underline underline-offset-4">
                      {t('detail.openRequest')}
                    </Link>
                  </>
                ) : null}
                {warning === 'ATTENDANCE_DIFFERENCES_OPEN' ? <OpenDifferences settlement={s} /> : null}
                {warning === 'LEAVE_WAITING' ? <OpenLeavesNote settlement={s} /> : null}
                {warning === 'LATE_UNPAID_LEAVE' ? <LateLeave settlement={s} /> : null}
                {warning === 'BUSINESS_TRIPS_UNPAID' ? <UnpaidNote settlement={s} kind="trips" /> : null}
                {warning === 'FLIGHT_TICKETS_UNPAID' ? <UnpaidNote settlement={s} kind="tickets" /> : null}
                {warning === 'BUSINESS_TRIPS_NO_AMOUNT' && mayOpenTrips(can) ? (
                  <>
                    {' '}
                    <Link href={TRIPS_PATHS.manage} className="font-medium underline underline-offset-4">
                      {t('openAttendance.toTrips')}
                    </Link>
                  </>
                ) : null}
                {warning === 'PAID_WITHOUT_SHEET' ? <OpenSheets settlement={s} /> : null}
                {/* The changed days themselves are in payroll's list, for whoever may read payroll (T-0231). */}
                {warning === 'ATTENDANCE_DIFFERENCES_OPEN' && can(PERMISSION.payrollRunRead) ? (
                  <>
                    {' '}
                    <Link href={PAYROLL_PATHS.openDifferences(s.employee_id)} className="font-medium underline underline-offset-4">
                      {t('warning.openDifferencesLink')}
                    </Link>
                  </>
                ) : null}
              </li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
    </div>
  );
}

/** Both calendars, one under the other: a table of this many columns has no room for them in one line. */
export function TwoDates({ day }: { day: string }) {
  const text = useDateFormatters().civil(day);
  return text.split(' · ').map((part) => (
    <span key={part} className="block whitespace-nowrap">
      {part}{' '}
    </span>
  ));
}
