import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { usePayGroupRoles } from '@/lib/payGroupRoles';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { mayListRoute } from '../routePermissions';
import { isCurrentPath } from '../router';
import { type NavMenu, menuFor } from './navModel';

/**
 * True when someone with only the employee's own menu has a request to decide: a department head or a
 * direct manager needs no other role for it (T-0184). One row of the inbox answers it; asked again on
 * another page until something is there, then the entry stays for the visit. A failure shows nothing.
 */
function useSomethingToApprove(enabled: boolean, currentPath: string): boolean {
  const client = useApiClient();
  const [found, setFound] = useState(false);
  const ask = enabled && !found;
  useEffect(() => {
    if (!ask) return;
    let active = true;
    void callApi(() => client.GET('/v1/approvals/inbox', { params: { query: { limit: 1 } } })).then((outcome) => {
      if (active && outcome.ok && outcome.data.items.length > 0) setFound(true);
    });
    return () => {
      active = false;
    };
  }, [client, ask, currentPath]);
  return enabled && (found || isCurrentPath('/approvals', currentPath));
}

/**
 * True for the named attendance reviewer of a pay group (T-0288): he holds no right that says so, but the server lists him the
 * sheets he reviews. Asked once; whoever reviews none is refused, and nothing is shown.
 */
function useReviewsSheets(enabled: boolean): boolean {
  const client = useApiClient();
  const month = useTodayCivilDate().slice(0, 7);
  const [found, setFound] = useState(false);
  const ask = enabled && !found;
  useEffect(() => {
    if (!ask) return;
    let active = true;
    void callApi(() => client.GET('/v1/time/sheets', { params: { query: { month } } })).then((outcome) => {
      if (active && outcome.ok && (outcome.data.items ?? []).some((sheet) => sheet.pay_group)) setFound(true);
    });
    return () => {
      active = false;
    };
  }, [client, ask, month]);
  return enabled && found;
}

/** The menu of the reader: only what he may open. */
export function useNavMenu(currentPath: string): NavMenu {
  const { can } = usePermissions();
  const selfService = useSelfServiceOnly();
  const approves = useSomethingToApprove(selfService, currentPath);
  const reviewsSheets = useReviewsSheets(selfService || !can(PERMISSION.timeAttendanceRead));
  const { state } = usePayGroupRoles();
  const managesGroup = state.status === 'ready' && state.groups.some(({ rights }) => rights.includes('VIEW'));
  return menuFor({ selfService, approves, managesGroup, reviewsSheets, may: (href) => mayListRoute(href, can) });
}
