import type { ApiClient } from '@datropix/api-client';
import { useEffect, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import type { MonthCheck } from './monthModel';
import { payrollApi } from './payrollApi';

/** An answer and when it came. */
export interface Checked {
  data: MonthCheck;
  at: string;
}

interface Known {
  answers: Map<string, Checked>;
  running: Map<string, Promise<CallOutcome<MonthCheck>>>;
}

/**
 * The last answers of this visit, in memory only. The check costs the server a whole calculation, so
 * the payroll page shows the count that is known and asks for a new one only when somebody presses.
 */
const known = new WeakMap<ApiClient, Known>();

function knownOf(client: ApiClient): Known {
  const found = known.get(client) ?? { answers: new Map(), running: new Map() };
  known.set(client, found);
  return found;
}

/** One question at a time for the same entity and month, however often it is asked. */
function ask(client: ApiClient, key: string, entity: string, month: string) {
  const { answers, running } = knownOf(client);
  const asked =
    running.get(key) ??
    callApi(() => payrollApi.monthCheck(client, { legal_entity_id: entity, month })).then((outcome) => {
      running.delete(key);
      if (outcome.ok) answers.set(key, { data: outcome.data, at: new Date().toISOString() });
      return outcome;
    });
  running.set(key, asked);
  return asked;
}

/** The check of one entity and month. Give the component a `key` of both. `atOnce` = somebody opened the list itself. */
export function useMonthCheck(entity: string, month: string, atOnce: boolean) {
  const client = useApiClient();
  const key = `${entity}/${month}`;
  const [last, setLast] = useState<Checked | null>(() => knownOf(client).answers.get(key) ?? null);
  const [busy, setBusy] = useState(atOnce);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const alive = useRef(true);

  async function check() {
    setBusy(true);
    setFailure(null);
    const outcome = await ask(client, key, entity, month);
    if (!alive.current) return;
    setBusy(false);
    if (outcome.ok) setLast(knownOf(client).answers.get(key) ?? null);
    else setFailure(outcome.failure);
  }

  useEffect(() => {
    alive.current = true;
    if (atOnce) void check();
    return () => {
      alive.current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per opening; entity and month are the component's key
  }, []);

  return { last, busy, failure, check };
}

/** The last answers of several entities for a month, and one check of them all: one after the other, each costs a calculation. */
export function useMonthChecks(entities: readonly string[], month: string) {
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  const [failures, setFailures] = useState<ReadonlyMap<string, ApiFailure>>(new Map());
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  async function checkAll() {
    setBusy(true);
    setFailures(new Map());
    const failed = new Map<string, ApiFailure>();
    for (const entity of entities) {
      const outcome = await ask(client, `${entity}/${month}`, entity, month);
      if (!alive.current) return;
      if (!outcome.ok) failed.set(entity, outcome.failure);
    }
    setFailures(failed);
    setBusy(false);
  }

  const { answers } = knownOf(client);
  return {
    busy,
    checkAll,
    results: entities.map((entity) => ({ entity, last: answers.get(`${entity}/${month}`) ?? null, failure: failures.get(entity) ?? null })),
  };
}

/** Payroll works on this month in another window right now: no fault, only wait. */
export const isPayrollBusy = (failure: ApiFailure): boolean => failure.details.some(({ code }) => code === 'PAYROLL_BUSY');
