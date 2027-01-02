import { Link } from '@/app/router';
import { Button, buttonVariants } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useMyEmployee } from '@/modules/time/timeUi';
import { TRIPS_PATHS } from './paths';
import { tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';
import { mayOpenTripPolicies, mayOpenTrips } from './ways';

const linkClasses = cn(buttonVariants({ variant: 'outline' }), 'max-md:h-11');

/**
 * Over the reader's own requests (T-0270). His trips, when he has one: a trip that somebody else asked for on his behalf is not among the
 * requests he sent. The trips of the employees, for who may open them and not the trip policies, where the button to them stands.
 */
export function TripLinks() {
  const { t } = useTripsTranslation();
  const { can } = usePermissions();
  const staff = mayOpenTrips(can) && !mayOpenTripPolicies(can);
  return (
    <div className="mb-4 flex flex-wrap items-center gap-2 empty:hidden">
      {can(PERMISSION.tripRead) ? <MyTripsLink /> : null}
      {staff ? (
        <Link href={TRIPS_PATHS.manage} className={linkClasses}>
          {t('links.staff')}
        </Link>
      ) : null}
    </div>
  );
}

const NOBODY: ClientResult<null> = { data: null, response: new Response() };

function MyTripsLink() {
  const { t } = useTripsTranslation();
  const client = useApiClient();
  const me = useMyEmployee();
  const known = me.state.status === 'ready';
  const id = me.state.status === 'ready' ? me.state.data.employee_id : null;
  // Always with his own number: without one, who reads the whole company is answered with the trips of everybody.
  const { state, reload } = useApiLoad(() => (id ? tripsApi.list(client, { employee_id: id, limit: 1 }) : Promise.resolve(NOBODY)), [client, id]);
  const failed = me.state.status === 'failed' ? { failure: me.state.failure, again: me.reload } : known && state.status === 'failed' ? { failure: state.failure, again: reload } : null;

  // Refused: he has no trips to see here. Anything else may hide one from him, so it is said.
  if (failed && failed.failure.kind !== 'denied')
    return (
      <InlineMessage tone="warning" role="status" className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <span>{t('links.failed')}</span>
        <Button type="button" size="sm" variant="outline" className="text-foreground max-md:h-11" aria-label={t('links.again')} onClick={failed.again}>
          {t('retry')}
        </Button>
      </InlineMessage>
    );
  if (state.status !== 'ready' || !state.data || state.data.items.length === 0) return null;
  return (
    <Link href={TRIPS_PATHS.mine} className={linkClasses}>
      {t('mine.title')}
    </Link>
  );
}
