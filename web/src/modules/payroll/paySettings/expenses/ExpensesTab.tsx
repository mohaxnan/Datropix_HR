import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { buttonVariants } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { payrollApi } from '../../payrollApi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { TicketPolicyPage } from './TicketPolicyPage';

const TAB = '/admin/settings/pay-components?tab=expenses';

/** The last tab of the pay components: benefits that are not part of a wage (T-0282). `&policy=ticket` opens the ticket policy. */
export function ExpensesTab() {
  const { t } = usePayrollTranslation();
  const open = new URLSearchParams(useLocationSearch()).get('policy') === 'ticket';
  if (open) return <TicketPolicyView />;
  return (
    <SettingsCard
      id="pay-tickets"
      title={t('paySettings.expenses.ticket.title')}
      about={t('paySettings.expenses.ticket.about')}
      action={
        <Link href={`${TAB}&policy=ticket`} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
          {t('paySettings.expenses.show')}
          <span className="sr-only">: {t('paySettings.expenses.ticket.title')}</span>
        </Link>
      }
    />
  );
}

function TicketPolicyView() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.ticketPolicy(client), [client]);
  return (
    <div className="flex flex-col gap-6">
      <Link href={TAB} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
        {t('paySettings.expenses.back')}
      </Link>
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <>
          <InlineMessage>{t('paySettings.expenses.ticket.later')}</InlineMessage>
          <TicketPolicyPage policy={state.data} onPolicy={setData} />
        </>
      )}
    </div>
  );
}
