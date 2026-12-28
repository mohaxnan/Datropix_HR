import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { useSelfServiceOnly } from '@/lib/selfService';
import { mayListRoute } from '../routePermissions';
import { isCurrentPath } from '../router';
import { COMPANY_NAV, COMPANY_NAV_FOOT, type NavGroup, SELF_SERVICE_NAV, visibleGroups, withInbox } from './navModel';

const INBOX_PATH = '/approvals';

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
  return enabled && (found || isCurrentPath(INBOX_PATH, currentPath));
}

/** What the reader sees of the navigation: the groups of the menu and its foot. */
export function useNavGroups(currentPath: string): { groups: NavGroup[]; foot: NavGroup[] } {
  const { can } = usePermissions();
  const selfService = useSelfServiceOnly();
  const approves = useSomethingToApprove(selfService, currentPath);
  const may = (href: string) => mayListRoute(href, can);
  if (selfService) return { groups: visibleGroups(approves ? withInbox(SELF_SERVICE_NAV) : SELF_SERVICE_NAV, may), foot: [] };
  return { groups: visibleGroups(COMPANY_NAV, may), foot: visibleGroups([COMPANY_NAV_FOOT], may) };
}
