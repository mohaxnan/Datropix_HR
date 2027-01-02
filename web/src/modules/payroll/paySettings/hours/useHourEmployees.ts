import { useApiClient } from '@/lib/api';
import { payrollApi } from '../../payrollApi';
import { useSearchedPages } from '../useSearchedPages';

/** Every active employee, or (`policyId`) who is placed in one policy, a page at a time; the server searches. */
export function useHourEmployees(policyId: string | null) {
  const client = useApiClient();
  const list = useSearchedPages((query) => payrollApi.hourPolicyEmployees(client, { policy_id: policyId ?? undefined, ...query }), [client, policyId]);
  return { ...list, searched: list.search !== '' };
}
