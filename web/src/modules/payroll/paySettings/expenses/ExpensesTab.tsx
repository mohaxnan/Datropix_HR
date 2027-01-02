import { BriefcaseIcon, PlaneIcon } from 'lucide-react';
import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingSpinner } from '@/components/states';
import { buttonVariants } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { TICKETS_PATHS } from '@/modules/tickets/paths';
import { mayOpenTickets } from '@/modules/tickets/ways';
import { TRIPS_PATHS } from '@/modules/trips/paths';
import { mayOpenTrips } from '@/modules/trips/ways';
import { payrollApi } from '../../payrollApi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { useSettingsGroup } from '../settingsGroup';
import { TicketPolicyPage } from './TicketPolicyPage';
import { TripPoliciesPage } from './TripPoliciesPage';

const TAB = '/admin/settings/pay-components?tab=expenses';

/** The last tab of the pay components: benefits that are not part of a wage. `&policy=` opens one of its policies. */
export function ExpensesTab() {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  const { can } = usePermissions();
  const mayTrips = mayOpenTrips(can);
  const open = new URLSearchParams(useLocationSearch()).get('policy');
  if (open === 'ticket') return <TicketPolicyView />;
  if (open === 'trip')
    return (
      <div className="flex flex-col gap-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <BackLink />
          {mayTrips ? (
            <Link href={TRIPS_PATHS.manage} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
              {t('paySettings.expenses.trip.trips')}
            </Link>
          ) : null}
        </div>
        <TripPoliciesPage />
      </div>
    );
  return (
    <div className="flex flex-col gap-6">
      {(['ticket', 'trip'] as const).map((policy) => (
        <SettingsCard
          key={policy}
          id={`pay-${policy}s`}
          title={t(`paySettings.expenses.${policy}.title`)}
          about={t(`paySettings.expenses.${policy}.about`)}
          icon={policy === 'ticket' ? <PlaneIcon /> : <BriefcaseIcon />}
          action={
            <Link href={keep(`${TAB}&policy=${policy}`)} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
              {t('paySettings.expenses.show')}
              <span className="sr-only">: {t(`paySettings.expenses.${policy}.title`)}</span>
            </Link>
          }
        />
      ))}
    </div>
  );
}

function BackLink() {
  const { t } = usePayrollTranslation();
  const { keep } = useSettingsGroup();
  return (
    <Link href={keep(TAB)} className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
      {t('paySettings.expenses.back')}
    </Link>
  );
}

function TicketPolicyView() {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => payrollApi.ticketPolicy(client), [client]);
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <BackLink />
        {mayOpenTickets(can) ? (
          <Link href={TICKETS_PATHS.manage} className={cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11')}>
            {t('paySettings.expenses.ticket.requests')}
          </Link>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingSpinner />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <TicketPolicyPage policy={state.data} onPolicy={setData} />
      )}
    </div>
  );
}
