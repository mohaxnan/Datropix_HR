import { mayListRoute } from '@/app/routePermissions';
import { PERMISSION } from '@/lib/permissions';
import { TICKETS_PATHS } from './paths';

type Can = (code: string) => boolean;

// The ways to the ticket requests, which have no entry in the menu. Convenience only: the server decides.

/** The ticket requests of the employees. */
export const mayOpenTickets = (can: Can): boolean => mayListRoute(TICKETS_PATHS.manage, can);
/** The ticket policy, where the button to the requests stands. */
export const mayOpenTicketPolicy = (can: Can): boolean => can(PERMISSION.payrollRunRead) || can(PERMISSION.payrollComponentManage);
