import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PAYROLL_PATHS } from '../../paths';
import { payrollApi } from '../../payrollApi';
import { Sar } from '../../payrollUi';
import { type Owing, type PersonOfRun, owingOf } from './transfersModel';
import { usePersonName } from './transfersUi';
import { useTransfersTranslation } from './useTransfersTranslation';

/** Names shown before "show all". */
const FEW = 5;

/**
 * The open payslip corrections against people who are about to be paid (spec 16 §6.2). Who pays for one group only may not
 * read them: he is told so, and nobody is called free of one.
 */
export function useAgainst() {
  const client = useApiClient();
  const company = usePermissions().can(PERMISSION.payrollRunRead);
  const { state, reload } = useApiLoad(async () => (company ? await payrollApi.openCorrections(client) : { data: { items: [] }, response: new Response() }), [client, company]);
  return {
    status: company ? state.status : ('hidden' as const),
    reload,
    of: (people: readonly PersonOfRun[]): Owing[] => (state.status === 'ready' ? owingOf(people, state.data.items) : []),
  };
}
export type Against = ReturnType<typeof useAgainst>;

/** That the corrections are not known here, and why. */
export function AgainstUnknown({ against, className }: { against: Against; className?: string }) {
  const { t } = useTransfersTranslation();
  if (against.status === 'hidden') {
    return (
      <InlineMessage tone="info" className={className}>
        {t('roles.corrections')}
      </InlineMessage>
    );
  }
  if (against.status !== 'failed') return null;
  return (
    <InlineMessage tone="warning" role="status" className={className}>
      <p>{t('payments.against.unknown')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={against.reload}>
        {t('approval.retry')}
      </Button>
    </InlineMessage>
  );
}

/** Who owes what. `links`: each name leads to his payslip; not in a form, whose content would be lost. */
export function AgainstList({ items, links = false, className }: { items: readonly Owing[]; links?: boolean; className?: string }) {
  const { t } = useTransfersTranslation();
  const nameOf = usePersonName();
  const [whole, setWhole] = useState(false);
  if (items.length === 0) return null;
  const shown = whole ? items : items.slice(0, FEW);
  return (
    <InlineMessage tone="warning" className={className}>
      <p className="font-medium">{t('transfers.against.title', { n: items.length })}</p>
      <ul className="mt-1 flex flex-col gap-1">
        {shown.map(({ person, amount, gone }) => (
          <li key={person.payslip_id}>
            {links ? (
              <Link href={PAYROLL_PATHS.payslip(person.run_id, person.employee.employee_id)} className="underline underline-offset-4 max-md:inline-flex max-md:min-h-11 max-md:items-center">
                {nameOf(person)}
              </Link>
            ) : (
              nameOf(person)
            )}{' '}
            · <Sar halalas={amount} unit /> · {t(gone ? 'transfers.against.gone' : 'transfers.against.next')}
          </li>
        ))}
      </ul>
      {shown.length < items.length ? (
        <Button type="button" size="sm" variant="ghost" className="mt-1 max-md:h-11" onClick={() => setWhole(true)}>
          {t('transfers.problem.all', { n: items.length })}
        </Button>
      ) : null}
    </InlineMessage>
  );
}

/** The same in a form, read again when it opens. */
export function AgainstInForm({ people }: { people: readonly PersonOfRun[] }) {
  const { t } = useTransfersTranslation();
  const against = useAgainst();
  if (against.status === 'loading') return <p role="status" className="text-sm text-muted-foreground">{t('transfers.against.loading')}</p>;
  return (
    <>
      <AgainstUnknown against={against} />
      <AgainstList items={against.of(people)} />
    </>
  );
}
