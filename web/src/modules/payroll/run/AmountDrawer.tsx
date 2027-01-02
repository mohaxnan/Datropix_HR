import { PencilIcon, Trash2Icon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { InsuranceBasis, WageCommission } from './InsuranceBasis';
import { CarriedForwardSection, DamageLineNote } from '../CarriedForward';
import { DeleteEntryDialog, EntryDialog } from '../EntryDialog';
import { EntryFilesButton, EntryFilesDialog } from '../EntryFiles';
import { isWithheld } from '../groupedTable';
import { isOutside } from '../EntryWayField';
import type { UncalculatedChanges } from '../runEntries';
import { entriesOfLine, isPartOfComponent, lineSource } from '../lineSource';
import { OutsideOvertimeSteps } from '../OutsideRun';
import { OvertimeSteps } from '../OvertimeExplanation';
import { outsideOvertime } from '../overtimeHours';
import { LineFormula, StoppedNote } from '../formula/LineFormula';
import { PRIOR_OVERPAYMENT, carriedOf, codeOfKey, formatHours, formatSar, isSalaryChange, itemKey, pricedAfterChange } from '../payrollModel';
import type { PayLine, Payslip, RunEntry } from '../payrollTypes';
import { CorrectedNote, Sar, type NamedLine, entryText, quantityText } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { useDateFormatters } from '@/lib/date';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { EntryTrail } from './EntryTrail';
import { JoinerDifference, useJoinerFacts } from './JoinerDifference';
import { isJoinerDifference, joinerLines } from './joinerModel';
import { NoValue } from './NoValue';
import type { RunMonth } from './runMonth';
import { type Fact, FactRows, PersonHead, SideDrawer, Steps } from './SideDrawer';
import { SalaryChanges } from './SalaryChanges';
import { changesBehind } from './changesInMonth';
import { SourceButtons } from './SourceDrawer';
import { ViolationCards, violationsOf } from './ViolationCards';
import { PERMISSION, usePermissions } from '@/lib/permissions';

/** Somebody of the run as the drawers name him. */
export interface DrawerPerson {
  id: string;
  name: string;
  code: string;
  job: string | null;
}

/** The salary itself: nobody adds it to the run. */
const SALARY_SOURCES: readonly string[] = ['contract', 'component'];

/**
 * One item of one person (T-0278 S3): how much, where it comes from, who entered and changed it and why. What was entered
 * in the run is changed and deleted here; what the calculation brought in leads to its record instead.
 */
export function AmountDrawer({
  month,
  person,
  payslip,
  item,
  label,
  lineLabel,
  changes,
  rule = [],
  before,
  after,
  onPerson,
  onLoans,
  back = false,
  onClose,
}: {
  month: RunMonth;
  person: DrawerPerson;
  payslip: Payslip;
  /** The item's key, as the columns of the table have it. */
  item: string;
  label: string;
  lineLabel: (line: NamedLine) => string;
  changes: UncalculatedChanges;
  /** How an allowance of the salary is worked out (`columnRules.ts`). */
  rule?: readonly string[];
  /** The people before and after him in the table; null = at its end. */
  before: string | null;
  after: string | null;
  onPerson: (id: string) => void;
  /** Opens the loans behind the item. */
  onLoans?: () => void;
  back?: boolean;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const joinerFacts = useJoinerFacts(payslip, month.run);
  const dates = useDateFormatters();
  const { run, items, editable, isNew } = month;
  const [editing, setEditing] = useState<RunEntry | null>(null);
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  const howId = useId();
  const amountRef = useRef<HTMLDivElement>(null);
  /** The button that deleted is gone: the amount takes the focus. */
  const [removed, setRemoved] = useState(0);
  useEffect(() => {
    if (removed > 0) amountRef.current?.focus();
  }, [removed]);

  const lines = payslip.lines.filter((line) => itemKey(line) === item);
  const line: Pick<PayLine, 'code' | 'kind'> = { kind: item.slice(0, item.indexOf(':')) as PayLine['kind'], code: codeOfKey(item) };
  const amount = lines.reduce((sum, one) => sum + one.amount, 0);
  const mine = items.filter((entry) => entry.employee_id === person.id);
  const entries = entriesOfLine(line, mine);
  const deduction = line.kind === 'DEDUCTION';
  /** His lines were not sent although he has pay: the amount is not known, which is not nothing. */
  const withheld = isWithheld(payslip);
  /** What the legal limit moves to the next month, perhaps all of it: then there is no line. */
  const carried = deduction ? carriedOf(payslip).filter(({ code }) => code === line.code) : [];
  /** Its formula could not be worked out: there is no line, and nobody entered it by hand either. */
  const stopped = !withheld && lines.length === 0 && payslip.facts.formula_stops?.some(({ code }) => code === line.code) === true;
  const source = lines[0] ? lineSource(lines[0], entries, payslip.facts) : stopped ? 'component' : 'entered';
  /** The days of several allowances, some of the contract and some added to it: no one source for the sum. */
  const mixed = isPartOfComponent(line.code) && new Set(lines.map((one) => lineSource(one, entries, payslip.facts))).size > 1;
  /** The entries of the month could not be read. */
  const unread = month.entries.state.status === 'failed';
  const byHand = source === 'entered' || source === 'sheetAndEntered';
  // What stands here is the last calculation; what was changed since is not in it.
  const gone = entriesOfLine(line, changes.gone.filter((entry) => entry.employee_id === person.id)).length > 0;
  /** The same item paid by hand outside the run: in no amount here (T-0280 S3f). */
  const outside = mine.filter((entry) => isOutside(entry) && entry.code === line.code && line.kind === 'EARNING');
  /** Hours have no amount of their own: what those paid by hand came to, the calculation says. */
  const apart = line.code === 'OVERTIME' && line.kind === 'EARNING' ? outsideOvertime(payslip.facts) : null;
  /** Neither calculated nor entered: no source to name. */
  const sourceless = lines.length === 0 && entries.length === 0 && !stopped && !gone && !unread;
  /** Nothing of this item in this month. */
  const none = sourceless && !withheld && carried.length === 0 && outside.length === 0 && !apart;
  const mayTrail = usePermissions().can(PERMISSION.payrollRunRead);
  // An amount newly entered outside changes nothing here, unless the line is what was moved out of the run.
  const outdated = byHand && (entries.some(isNew) || (lines.length > 0 && outside.some(isNew)) || gone || (entries.length === 0 && !unread && !sourceless && run.needs_recalculation));
  // All the allowances of his are for the same days.
  const sameDays = isPartOfComponent(line.code) && new Set(lines.map((one) => one.quantity_x100 ?? (one.quantity ?? 0) * 100)).size === 1;
  const quantity = lines.length === 1 || sameDays ? lines[0]! : null;
  // The column stands for every type of loan; his own has its name. So has a cut of his pay beside the raises of others.
  const title = quantity?.code === 'LOAN_PAYOUT' ? lineLabel(quantity) : isSalaryChange(line) && lines.length > 0 ? lineLabel({ code: line.code, amount }) : label;
  /** The days before joining: the basic salary and the allowances are one matter, whichever column was opened. */
  const joiner = isJoinerDifference(line) && lines.length > 0 && !withheld;
  const boxed = joiner ? joinerLines(payslip).reduce((sum, one) => sum + one.amount, 0) : amount;
  const sourceFact: Fact[] = stopped || sourceless || withheld || mixed ? [] : [{ label: t('drawer.source'), value: t(source === 'entered' ? 'drawer.byHand' : `panel.source.${source}`) }];
  /** His pay changed inside the month, and this item is of it: from when, from how much, and who entered it (T-0280 S7). */
  const salaryChanges = changesBehind(payslip.facts, lines);
  /** Each violation has a card with its own amount. */
  const violations = lines.length > 0 && !withheld ? violationsOf(payslip, line.code) : [];
  const facts: Fact[] = [
    ...(violations.length > 0 ? [] : [{ label: t('drawer.amount'), value: withheld ? <NoValue why={t('drawer.notKnown')} /> : <Sar halalas={amount} unit /> }]),
    // Several loans paid out in one run: each with the name of its type. The days of several allowances: each by itself.
    ...(lines.length > 1 && (line.code === 'LOAN_PAYOUT' || isPartOfComponent(line.code)) ? lines.map((one) => ({ label: lineLabel(one), value: <Sar halalas={one.amount} unit /> })) : []),
    ...(quantity?.quantity != null && quantity.unit
      ? [
          {
            label: t(quantity.unit === 'DAYS' ? 'drawer.days' : 'drawer.hours'),
            value: quantityText(quantity, t),
          },
        ]
      : []),
    ...(quantity?.rate_bp != null ? [{ label: t('drawer.rate'), value: <bdi dir="ltr">{(quantity.rate_bp / 100).toFixed(2)}%</bdi> }] : []),
    ...(line.code === 'GOSI_EMPLOYEE' && !withheld && payslip.social_insurance
      ? [
          ...(payslip.social_insurance.insurable_wage === null ? [] : [{ label: t('person.insurance.wage'), value: <Sar halalas={payslip.social_insurance.insurable_wage} unit /> }]),
          { label: t('person.insurance.employer'), value: <Sar halalas={payslip.social_insurance.employer_share} unit /> },
        ]
      : []),
    // What the basic salary was on which days of the month, in a payslip that does not name its changes.
    ...(line.code === 'SALARY_CHANGE_BASIC' && salaryChanges.length === 0
      ? (payslip.facts.attendance?.rates?.stretches ?? []).map(({ days, monthly_basic }) => ({ label: t('drawer.stretch', { days: t('payslip.days', { count: days }) }), value: <Sar halalas={monthly_basic} unit /> }))
      : []),
    // Each violation says itself what it is calculated on.
    ...(violations.length > 0 ? [] : sourceFact),
  ];
  /** Not about an amount typed by hand, nor about the 0.00 of somebody without it. The formula itself stands in `LineFormula`. */
  const how = lines.length > 0 && !withheld && !byHand ? rule.filter((key) => key !== 'allowance.formula') : [];
  const whose = <PersonHead name={person.name} code={person.code} job={person.job} />;
  // Of several entries each says its own value; one alone says the calculated amount when it is another.
  const named = entries.length > 1 || entries.some(isNew) || source === 'sheetAndEntered';

  return (
    <SideDrawer title={title} back={back} onClose={onClose}>
      <PersonHead name={person.name} code={person.code} job={person.job}>
        <Steps onPrevious={before ? () => onPerson(before) : null} onNext={after ? () => onPerson(after) : null} />
      </PersonHead>
      <div ref={amountRef} tabIndex={-1} className="rounded-card bg-muted px-4 py-5 text-center outline-none">
        <p className="text-sm text-muted-foreground">{joiner ? words('joiner.total') : t('drawer.totalOf', { item: title })}</p>
        <p className={cn('mt-1 text-xl font-bold', deduction && amount > 0 && 'text-danger-fg')}>
          {withheld ? <NoValue why={t('drawer.notKnown')} /> : <Sar halalas={deduction ? -amount : boxed} signed={deduction && amount > 0} unit />}
        </p>
        {joiner && boxed !== amount ? (
          <p className="mt-1 text-sm text-muted-foreground">
            {words('joiner.ofColumn')} <Sar halalas={amount} unit />
          </p>
        ) : null}
      </div>
      {outdated ? <InlineMessage tone="warning">{t('drawer.outdated')}</InlineMessage> : null}
      {none ? <p className="text-sm text-muted-foreground">{t('drawer.none')}</p> : null}
      {withheld ? <InlineMessage tone="warning">{t('drawer.withheld')}</InlineMessage> : null}
      {joiner || facts.length > 0 ? <FactRows facts={joiner ? [...joinerFacts, ...sourceFact] : facts} /> : null}
      <ViolationCards key={person.id} records={violations} label={title} whose={whose} />
      {joiner ? <JoinerDifference payslip={payslip} run={run} lineLabel={lineLabel} /> : null}
      {apart ? (
        <>
          <InlineMessage>{t('outsideRun.alsoOvertime', { hours: t('payslip.hours', { h: formatHours(apart.minutes ?? 0) }), amount: formatSar(apart.amount) })}</InlineMessage>
          <OutsideOvertimeSteps item={apart} facts={payslip.facts} />
        </>
      ) : null}
      {line.code !== 'OVERTIME' && outside.length > 0 ? <InlineMessage>{t('outsideRun.also', { amount: formatSar(outside.reduce((sum, entry) => sum + (entry.amount ?? 0), 0)) })}</InlineMessage> : null}
      <CarriedForwardSection lines={carried} />
      {/* About an amount that is there: not with the 0.00 of somebody who has none of it. */}
      {lines.length > 0 ? <DamageLineNote code={line.code} /> : null}
      {lines.length > 0 && line.code === 'LOAN_PAYOUT' ? <InlineMessage>{t(run.is_trial ? 'runLoans.payout.trial' : 'runLoans.payout.about')}</InlineMessage> : null}
      {lines.map((one, index) => (one.overtime ? <OvertimeSteps key={index} line={one} basis={one.overtime} /> : null))}
      {lines.map((one, index) => (one.formula ? <LineFormula key={index} basis={one.formula} code={one.code} /> : null))}
      {how.length > 0 ? (
        <section aria-labelledby={howId} className="flex flex-col gap-2 rounded-card bg-muted px-3.5 py-3 text-sm" data-amount-rule="">
          <h3 id={howId} className="font-semibold">
            {words('joiner.how')}
          </h3>
          {how.map((key) => (
            <p key={key} className="text-muted-foreground">
              {t(`columnRule.${key}`)}
            </p>
          ))}
        </section>
      ) : null}
      {line.code === 'GOSI_EMPLOYEE' && !withheld ? (
        <>
          <WageCommission halalas={payslip.facts.insurable_commission} />
          <InsuranceBasis payslip={payslip} />
        </>
      ) : null}
      {salaryChanges.length > 0 ? <SalaryChanges key={`${person.id} ${run.calculated_at}`} runId={run.id} payslip={payslip} changes={salaryChanges} labelOf={(code) => lineLabel({ code })} /> : null}
      {pricedAfterChange(payslip.lines, lines) ? <p className="text-sm text-muted-foreground">{t('changeNote')}</p> : null}
      <StoppedNote payslip={payslip} code={line.code} />
      {entries.map((entry) => (
        <div key={entry.id} className="flex flex-col gap-2 text-sm" data-entry={entry.id}>
          {named ? (
            <p className="font-semibold">
              {entry.amount === null ? entryText(entry, t) : <Sar halalas={entry.amount} unit />}
              {isNew(entry) ? <span className="ms-2 font-normal text-warning-fg">{t('row.uncalculated')}</span> : null}
            </p>
          ) : null}
          {entry.note ? (
            <p className="wrap-anywhere text-muted-foreground">
              {t('col.note')}: {entry.note}
            </p>
          ) : null}
          {entry.code === PRIOR_OVERPAYMENT && deduction ? (
            <p className={entry.consent_on ? 'text-muted-foreground' : 'text-warning-fg'}>
              {entry.consent_on ? t('consent.given', { date: dates.civil(entry.consent_on) }) : t('consent.none')}
            </p>
          ) : null}
          {isNew(entry) ? null : <CorrectedNote entry={entry} stale={run.needs_recalculation} />}
          {editable ? (
            <div className="grid grid-cols-2 gap-2">
              {/* A server without versions cannot change an entry (EditEntryButton). */}
              {entry.version === undefined ? null : (
                <Button type="button" variant="outline" className="max-md:h-11" onClick={() => setEditing(entry)}>
                  <PencilIcon aria-hidden="true" />
                  {t('edit.open')} {named ? <span className="sr-only">{entryText(entry, t)}</span> : null}
                </Button>
              )}
              <Button type="button" variant="outline" className="border-danger-border text-danger-fg hover:bg-danger-bg hover:text-danger-fg max-md:h-11" onClick={() => setRemoving(entry)}>
                <Trash2Icon aria-hidden="true" />
                {t('entries.remove')} {named ? <span className="sr-only">{entryText(entry, t)}</span> : null}
              </Button>
            </div>
          ) : null}
          <div className="empty:hidden">
            <EntryFilesButton entry={entry} editable={editable} of={label} onOpen={() => setFilesOf(entry)} />
          </div>
        </div>
      ))}
      {/* Without the entries nothing can be changed or deleted here: that is said, not just missing. */}
      {byHand && editable && unread ? (
        <InlineMessage tone="warning">
          <p>{t('drawer.entriesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={month.entries.reload}>
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      <SourceButtons run={run} payslip={payslip} code={line.code} source={source} whose={whose} onLoans={onLoans} />
      {/* Who changed what is a record of the whole company: a role in the group does not open it. Who changed the salary stands above. */}
      {mayTrail && !(isSalaryChange(line) && salaryChanges.length > 0) ? (
        <EntryTrail
          // The history of one person is never shown under the name of the next.
          key={`${person.id} ${item}`}
          runId={run.id}
          employeeId={person.id}
          line={line}
          entryIds={entries.map(({ id }) => id)}
          version={mine.map(({ id, version }) => `${id}:${version}`).join()}
          calculated={!byHand && amount > 0 && !SALARY_SOURCES.includes(source) && run.calculated_at ? { at: run.calculated_at, amount } : null}
          lineLabel={lineLabel}
        />
      ) : null}
      {editing ? (
        <EntryDialog
          drawer
          item={{ code: editing.code, label, whose }}
          run={run}
          employeeId={editing.employee_id}
          existing={items.filter((entry) => entry.id !== editing.id)}
          editing={items.find((entry) => entry.id === editing.id) ?? editing}
          fixedKind
          source="TABLE_CELL"
          name={person.name}
          title={() => t('drawer.editTitle', { item: label })}
          submitLabel={() => t('edit.save')}
          onClose={() => setEditing(null)}
          onRefused={(refusal) => (refusal === 'closed' ? month.onStale() : undefined)}
          onStale={month.onEntryStale}
          onEdited={(old, now) => {
            setEditing(null);
            month.onEdited(old, now);
          }}
        />
      ) : null}
      {removing ? (
        <DeleteEntryDialog
          entry={removing}
          name={person.name}
          month={run.month}
          source="TABLE_CELL"
          onClose={() => setRemoving(null)}
          onRefused={month.onStale}
          onDeleted={() => {
            setRemoving(null);
            setRemoved((n) => n + 1);
            month.onDeleted(removing);
          }}
        />
      ) : null}
      {filesOf ? (
        <EntryFilesDialog
          entry={filesOf}
          readOnly={!editable}
          onClose={() => {
            setFilesOf(null);
            month.onFilesClosed();
          }}
        />
      ) : null}
    </SideDrawer>
  );
}
