import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi, isUnsure } from '@/lib/apiResult';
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

/** The month `by` months after `month` (YYYY-MM). */
const monthAfter = (month: string, by: number) => new Date(Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5, 7)) - 1 + by, 1)).toISOString().slice(0, 7);

/**
 * True for the named attendance reviewer of a pay group (T-0288): he holds no right that says so, but the server lists him the
 * sheets he reviews. His group may have a sheet of its own only from the next month, or had its last one in the month before
 * (q1131-2). Whoever reviews none is refused for every month: asked once. A read that failed is repeated on another page.
 */
function useReviewsSheets(enabled: boolean, currentPath: string): boolean {
  const client = useApiClient();
  const month = useTodayCivilDate().slice(0, 7);
  const [answer, setAnswer] = useState<boolean | null>(null);
  const ask = enabled && answer === null;
  useEffect(() => {
    if (!ask) return;
    let active = true;
    void (async () => {
      for (const by of [0, 1, -1]) {
        const outcome = await callApi(() => client.GET('/v1/time/sheets', { params: { query: { month: monthAfter(month, by) } } }));
        if (!active) return;
        if (!outcome.ok && isUnsure(outcome.failure)) return;
        if (!outcome.ok && outcome.failure.code === 'FORBIDDEN') return setAnswer(false);
        if (outcome.ok && (outcome.data.items ?? []).some((sheet) => sheet.pay_group)) return setAnswer(true);
      }
      setAnswer(false);
    })();
    return () => {
      active = false;
    };
  }, [client, ask, month, currentPath]);
  return enabled && answer === true;
}

/** The menu of the reader: only what he may open. */
export function useNavMenu(currentPath: string): NavMenu {
  const { can } = usePermissions();
  const selfService = useSelfServiceOnly();
  const approves = useSomethingToApprove(selfService, currentPath);
  const reviewsSheets = useReviewsSheets(selfService || !can(PERMISSION.timeAttendanceRead), currentPath);
  const { state } = usePayGroupRoles();
  const managesGroup = state.status === 'ready' && state.groups.some(({ rights }) => rights.includes('VIEW'));
  return menuFor({ selfService, approves, managesGroup, reviewsSheets, may: (href) => mayListRoute(href, can) });
}
