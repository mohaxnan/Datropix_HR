import { UsersIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { EmptyState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useIsWide } from '@/lib/useIsWide';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../../paths';
import { Sar, moneyClasses, tdClasses, thClasses } from '../../payrollUi';
import { PickBox, SelectionBar } from '../../RunSelection';
import { useTransfersTranslation } from './useTransfersTranslation';
import { PeopleTools } from './PeopleTools';
import { type BlockPerson, type RunPaymentBlock, amountOf, inRest } from './transfersModel';
import { usePeopleFilter, usePersonName } from './transfersUi';

/** Whom of one block a transfer takes, or who is marked paid now. Only those who are in no transfer and not paid. */
export function ChoosePeople({ run, block, onStep }: { run: { id: string; month: string }; block: RunPaymentBlock; onStep: (step: 'pay' | 'prepare', people: BlockPerson[]) => void }) {
  const { t } = useTransfersTranslation();
  const wide = useIsWide();
  const monthLabel = useMonthLabel();
  const nameOf = usePersonName();
  const rest = block.people.filter(inRest);
  const list = usePeopleFilter(rest);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const rows = list.shown;
  const pickable = rows.filter((person) => !person.is_own);
  const picked = rest.filter((person) => chosen.has(person.payslip_id) && !person.is_own);
  const way = t(`transfers.way.${block.way}`);

  const choose = (people: readonly BlockPerson[], on: boolean) =>
    setChosen((prev) => {
      const next = new Set(prev);
      for (const { payslip_id: id } of people) {
        if (on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  const box = (person: BlockPerson) =>
    person.is_own ? null : <PickBox label={t('pick.one', { name: nameOf(person) })} checked={chosen.has(person.payslip_id)} onChange={(on) => choose([person], on)} />;
  const all = (
    <PickBox
      label={t('pick.all', { n: pickable.length })}
      checked={pickable.length > 0 && pickable.every((person) => chosen.has(person.payslip_id))}
      some={pickable.some((person) => chosen.has(person.payslip_id))}
      onChange={(on) => choose(pickable, on)}
    />
  );
  /** Why he has no box, what is missing in his file, and the month when it is not the month of the run. */
  const notes = (person: BlockPerson) =>
    [
      person.month === run.month ? null : t('payments.earlier.line', { month: monthLabel(person.month) }),
      person.is_own ? t('payments.own') : null,
      ...person.problems.map((problem) => t(`transfers.problem.${problem}.title`)),
    ].filter((text) => text !== null);

  return (
    <section aria-labelledby="choose-people">
      <p className="mb-3 text-sm">
        <Link href={PAYROLL_PATHS.payments(run.id)} className="text-primary underline-offset-4 hover:underline">
          {t('transfers.choose.back')}
        </Link>
      </p>
      <h2 id="choose-people" className="text-lg font-semibold">
        {t('transfers.choose.title', { way })}
      </h2>
      <p className="mb-4 text-sm text-muted-foreground">{t('transfers.choose.lead')}</p>
      {rest.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('transfers.choose.empty')} />
      ) : (
        <>
          <PeopleTools list={list} />
          {rows.length === 0 ? (
            <EmptyState icon={UsersIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
          ) : wide ? (
            <TableRegion label={way}>
              <table className="w-full text-sm">
                <caption className="sr-only">{way}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <td className="ps-2">{all}</td>
                    <th scope="col" className={thClasses}>{t('col.employee')}</th>
                    <th scope="col" className={thClasses}>{t('facts.department')}</th>
                    <th scope="col" className={thClasses}>{t('facts.jobTitle')}</th>
                    <th scope="col" className={moneyClasses}>{t('col.net')}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((person) => (
                    <tr key={person.payslip_id} className="border-t border-border">
                      <td className="ps-2">{box(person)}</td>
                      <th scope="row" className={thClasses}>
                        {nameOf(person)}
                        <span className="block text-xs font-normal text-muted-foreground">
                          <bdi dir="ltr" className="font-mono">{person.employee.employee_code}</bdi>
                        </span>
                        {notes(person).map((note) => (
                          <span key={note} className="block text-xs font-normal text-muted-foreground">{note}</span>
                        ))}
                      </th>
                      <td className={tdClasses}>{list.fact(person, 'department') ?? '—'}</td>
                      <td className={tdClasses}>{list.fact(person, 'jobTitle') ?? '—'}</td>
                      <td className={`${moneyClasses} font-semibold`}>
                        <Sar halalas={person.amount} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          ) : (
            <>
              <div className="mb-2 flex items-center gap-1 text-sm">
                {all}
                <span aria-hidden="true">{t('payments.pickAll')}</span>
              </div>
              <ul aria-label={way} className="flex flex-col gap-3">
                {rows.map((person) => (
                  <li key={person.payslip_id} className="flex items-start gap-1 rounded-card border border-border bg-card p-3 text-sm">
                    {box(person)}
                    <div className="min-w-0 flex-1">
                      <p className="flex flex-wrap items-baseline justify-between gap-2">
                        <span className="font-medium">{nameOf(person)}</span>
                        <span className="text-base font-semibold"><Sar halalas={person.amount} unit /></span>
                      </p>
                      <p className="text-xs text-muted-foreground">
                        <bdi dir="ltr" className="font-mono">{person.employee.employee_code}</bdi>
                        {list.fact(person, 'department') ? ` · ${list.fact(person, 'department')}` : null}
                      </p>
                      {notes(person).map((note) => (
                        <p key={note} className="text-xs text-muted-foreground">{note}</p>
                      ))}
                    </div>
                  </li>
                ))}
              </ul>
            </>
          )}
          <SelectionBar
            chosen={new Map(picked.map((person) => [person.payslip_id, nameOf(person)]))}
            hidden={picked.filter((person) => !rows.includes(person)).length}
            onClear={() => setChosen(new Set())}
            onAdd={null}
          >
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <span className="me-auto font-semibold">
                {t('payments.chosenSum')} <Sar halalas={amountOf(picked)} unit />
              </span>
              <Button type="button" size="sm" className="max-md:h-11 max-md:w-full" onClick={() => onStep('pay', picked)}>
                {t('transfers.pay.open')}
              </Button>
              <Button type="button" size="sm" variant="outline" className="max-md:h-11 max-md:w-full" onClick={() => onStep('prepare', picked)}>
                {t('transfers.entry.prepare')}
              </Button>
            </div>
          </SelectionBar>
        </>
      )}
    </section>
  );
}
