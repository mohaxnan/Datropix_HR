import type { Schemas } from '@datropix/api-client';
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { useOptionalSession } from '@/modules/auth/session';
import { useApiClient } from './api';
import { type ApiFailure, callApi } from './apiResult';
import { PERMISSION, usePermissions } from './permissions';

export type GroupRight = Schemas['GroupRight'];

/** The company-wide permission each right of a pay group is a part of (`GroupRight::permission` of the server). */
export const PERMISSION_OF_RIGHT: Readonly<Record<GroupRight, string>> = {
  VIEW: PERMISSION.payrollRunRead,
  PREPARE: PERMISSION.payrollRunManage,
  EDIT_AMOUNTS: PERMISSION.payrollRunEditAmounts,
  LOCK: PERMISSION.payrollRunLock,
  EXPORT: PERMISSION.payrollRunExport,
  RECORD_PAYMENTS: PERMISSION.payrollRunManage,
  PAY_OUTSIDE: PERMISSION.payrollRunPayOutside,
  CHANGE_SETTINGS: PERMISSION.payrollComponentManage,
};

type RolesState = { status: 'loading' } | { status: 'ready'; groups: ReadonlyArray<Schemas['MyPayGroup']> } | { status: 'failed'; failure: ApiFailure };

interface PayGroupRoles {
  /** The pay groups the reader is a payroll manager of. Empty also for whoever holds every payroll right of the company: he needs none. */
  state: RolesState;
  /** Asks again. A known answer stays until the next one is here, and also when none comes: why, is then the answer here. */
  refresh: () => Promise<ApiFailure | null>;
}

const NONE: RolesState = { status: 'ready', groups: [] };
const LOADING: RolesState = { status: 'loading' };
const RolesContext = createContext<PayGroupRoles>({ state: NONE, refresh: () => Promise.resolve(null) });

export const usePayGroupRoles = (): PayGroupRoles => useContext(RolesContext);

const PATH = '/v1/payroll/my-pay-groups';

/**
 * The roles of the reader in pay groups (T-0280 S1c), for the menu and the payroll pages. Hiding is convenience only: the
 * server decides on every call. Asked again when the window comes back into sight and when a payroll call is refused:
 * the role may have been taken meanwhile.
 */
export function PayGroupRolesProvider({ children }: { children: ReactNode }) {
  const client = useApiClient();
  const session = useOptionalSession();
  const { can } = usePermissions();
  const reader = session?.state.status === 'signed-in' ? session.state.session.membership_id : null;
  const asks = reader !== null && Object.values(PERMISSION_OF_RIGHT).some((code) => !can(code));
  const key = asks ? reader : null;
  const [answer, setAnswer] = useState<{ key: string; state: RolesState } | null>(null);
  const running = useRef<{ key: string; done: Promise<ApiFailure | null> } | null>(null);

  const refresh = useCallback((): Promise<ApiFailure | null> => {
    if (key === null) return Promise.resolve(null);
    if (running.current?.key === key) return running.current.done;
    const done = callApi(() => client.GET(PATH)).then((outcome) => {
      // 403: a manager of no group who has no payslips of his own either.
      const failure = outcome.ok || outcome.failure.kind === 'denied' ? null : outcome.failure;
      if (running.current?.key !== key) return failure;
      running.current = null;
      setAnswer((before) => {
        const known = before?.key === key && before.state.status === 'ready' ? before.state : null;
        if (failure) return known ? before : { key, state: { status: 'failed', failure } };
        const groups = outcome.ok ? outcome.data.items : [];
        return known && JSON.stringify(known.groups) === JSON.stringify(groups) ? before : { key, state: { status: 'ready', groups } };
      });
      return failure;
    });
    running.current = { key, done };
    return done;
  }, [client, key]);

  const state = key === null ? NONE : answer?.key === key ? answer.state : LOADING;
  const manages = state.status === 'ready' && state.groups.length > 0;

  useEffect(() => {
    void refresh();
    const seen = () => {
      if (document.visibilityState === 'visible') void refresh();
    };
    document.addEventListener('visibilitychange', seen);
    return () => document.removeEventListener('visibilitychange', seen);
  }, [refresh]);

  useEffect(() => {
    if (!manages) return;
    const refused = {
      onResponse({ response, schemaPath }: { response: Response; schemaPath: string }) {
        if (response.status === 403 && schemaPath.startsWith('/v1/payroll/') && schemaPath !== PATH) void refresh();
      },
    };
    client.use(refused);
    return () => client.eject(refused);
  }, [client, manages, refresh]);

  const value = useMemo(() => ({ state, refresh }), [state, refresh]);
  return <RolesContext.Provider value={value}>{children}</RolesContext.Provider>;
}
