import { CalculatorIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import type { LateChanges, LateDifference, LatePerson } from './lateChanges';
import type { PayrollRun } from './payrollTypes';
import { Sar } from './payrollUi';
import { LineButton, RunLine } from './run/RunLine';
import { usePayrollTranslation } from './usePayrollTranslation';

const FIRST = 10;

/**
 * On the page: why the run was not sent or locked, with the recalculation; after it, that there are differences to look
 * at (T-0217, T-0219). Who and by how much stands in the panel. Each refusal and each result is read out from its start.
 */
export function LateChangesLine({
  late,
  mayManage,
  calculating,
  onCalculate,
  onDetails,
}: {
  late: LateChanges;
  /** Who locks may not be who calculates. */
  mayManage: boolean;
  calculating: boolean;
  onCalculate: () => void;
  onDetails: () => void;
}) {
  const { t } = usePayrollTranslation();
  if (late.step === 'compared') {
    return (
      <RunLine key="compared" tone="info" turn={1} role="status" actions={<LineButton dialog onClick={onDetails}>{t('runPage.line.details')}</LineButton>}>
        {t('late.comparedTitle')}
      </RunLine>
    );
  }
  const { people } = late;
  return (
    <RunLine
      key="refused"
      tone="danger"
      turn={late.count}
      actions={
        <>
          {people.length > 0 ? (
            <LineButton dialog onClick={onDetails}>
              {t('runPage.line.details')}
            </LineButton>
          ) : null}
          {mayManage ? (
            <Button type="button" size="sm" className="max-md:h-11" disabled={calculating} onClick={onCalculate}>
              <CalculatorIcon aria-hidden="true" />
              {calculating ? t('run.calculating') : t('run.recalculate')}
            </Button>
          ) : null}
        </>
      }
    >
      <span className="font-semibold">{t(late.at === 'lock' ? 'lock.refusedTitle' : 'send.refusedTitle')}</span>{' '}
      {people.length > 0 ? t('runPage.line.late', { count: people.length }) : t(late.sheet ? 'late.refusedSheet' : 'late.refusedUnnamed')}
      {mayManage ? null : ` ${t('late.nextOther')}`}
    </RunLine>
  );
}

/** In its panel: person by person what changed and why; after the calculation, by how much. */
export function LateChangesPanel({ late, run, mayManage }: { late: LateChanges; run: PayrollRun; mayManage: boolean }) {
  const { t } = usePayrollTranslation();
  const compared = late.step === 'compared';
  const people: readonly (LatePerson | LateDifference)[] = compared ? (late.differences ?? []) : late.people;
  return (
    <div className="flex flex-col gap-2 text-sm">
      {compared ? (
        <>
          <p>
            {t('late.total')} <BeforeAfter before={late.netBefore} after={run.net_total} />
          </p>
          <p>{t(late.differences === null ? 'late.compareFailed' : people.length === 0 ? 'late.noDifference' : 'late.compared')}</p>
        </>
      ) : (
        <p>{t(!mayManage ? 'late.nextOther' : late.at === 'lock' ? 'late.nextLock' : 'late.nextSend')}</p>
      )}
      {people.length > 0 ? <People people={people} /> : null}
    </div>
  );
}

/** In the dialog that sends or locks, with its button still there to press again: the run could not be checked just now. */
export function RunBusy({ at }: { at: 'send' | 'lock' }) {
  const { t } = usePayrollTranslation();
  return (
    <InlineMessage tone="warning" role="alert">
      {t(at === 'lock' ? 'lock.busy' : 'send.busy')}
    </InlineMessage>
  );
}

function People({ people }: { people: readonly (LatePerson | LateDifference)[] }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const [all, setAll] = useState(false);
  const names = new Map(directory.list.map((employee) => [employee.employee_code, pick(employee.full_name_ar, employee.full_name_en)]));
  return (
    <>
      <ul className="mt-2 flex list-disc flex-col gap-1 ps-5">
        {(all ? people : people.slice(0, FIRST)).map((person) => (
          <li key={person.code}>
            <Name name={names.get(person.code)} code={person.code} />
            {': '}
            {person.reasons.length > 0 ? person.reasons.map((reason) => t(`late.reason.${reason}`)).join(t('common.comma')) : t('late.reason.none')}
            {'before' in person ? (
              <span className="block">
                {t('late.net')} <BeforeAfter before={person.before} after={person.after} />
              </span>
            ) : null}
          </li>
        ))}
      </ul>
      {!all && people.length > FIRST ? (
        <Button type="button" size="sm" variant="outline" className="mt-2" onClick={() => setAll(true)}>
          {t('late.showAll', { n: people.length })}
        </Button>
      ) : null}
    </>
  );
}

/** The number alone when the name is not known (still loading, or not visible to this user). */
function Name({ name, code }: { name: string | undefined; code: string }): ReactNode {
  return (
    <span className="font-medium">
      {name ? `${name} ` : null}
      <bdi dir="ltr">{name ? `(${code})` : code}</bdi>
    </span>
  );
}

function BeforeAfter({ before, after }: { before: number | null; after: number | null }) {
  const { t } = usePayrollTranslation();
  if (before !== null && before === after) {
    return (
      <>
        {t('late.same')} <Sar halalas={before} unit />
      </>
    );
  }
  return (
    <>
      {t('late.was')} {before === null ? t('late.notInRun') : <Sar halalas={before} />}
      {t('common.comma')}
      {t('late.is')} {after === null ? t('late.notInRun') : <Sar halalas={after} />} (
      <Sar halalas={(after ?? 0) - (before ?? 0)} signed unit />)
    </>
  );
}
