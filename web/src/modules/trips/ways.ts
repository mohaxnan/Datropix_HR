import { mayListRoute } from '@/app/routePermissions';
import { PERMISSION } from '@/lib/permissions';
import { TRIPS_PATHS } from './paths';

type Can = (code: string) => boolean;

// The ways to the trips, which have no entry in the menu. Convenience only: the server decides.

/** The trips of the employees. */
export const mayOpenTrips = (can: Can): boolean => mayListRoute(TRIPS_PATHS.manage, can);
/** The trip policies, where the button to the trips stands. */
export const mayOpenTripPolicies = (can: Can): boolean => can(PERMISSION.payrollRunRead) || can(PERMISSION.payrollComponentManage);
