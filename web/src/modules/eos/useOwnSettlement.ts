import { useOptionalSession } from '@/modules/auth/session';
import { useMyEmployee } from '@/modules/time/timeUi';

/**
 * Is this the settlement of the person who reads it? Nobody prepares, changes or sends his own, the account owner excepted: there may be
 * nobody else. `unknown` while it is being read; where it cannot be read, the server refuses.
 */
export function useOwnSettlement(employeeId: string | null): 'own' | 'free' | 'unknown' {
  const me = useMyEmployee();
  const session = useOptionalSession()?.state;
  if (me.state.status === 'loading') return 'unknown';
  if (me.state.status !== 'ready' || me.state.data.employee_id !== employeeId) return 'free';
  const view = session?.status === 'signed-in' ? session.session : null;
  const owner = view?.memberships.find((one) => one.tenant_id === view.tenant_id)?.role_codes.includes('owner') ?? false;
  return owner ? 'free' : 'own';
}
