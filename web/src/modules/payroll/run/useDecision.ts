import { useEffect, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';

/** A decision that ends the request reaches the run a moment later, by a job of the server: asked for again after so many ms. */
const LATER = [0, 700, 1500, 3000];

/** One turn of a request: the next step of the same request is another question. */
const turnOf = ({ id, activation }: Pick<ApprovalRequest, 'id' | 'activation'>) => `${id}:${activation}`;

/**
 * What follows a decision taken on the run page (q1098-3). It is stored when the server says so: from then on it is not
 * asked for again, and the page reads on until the run has followed. `late` = it has not after the last time.
 */
export function useDecision(run: PayrollRun, { onRun, onRequest }: { onRun: (next: PayrollRun) => void; /** The request is another one now. */ onRequest: () => void }) {
  const client = useApiClient();
  const [taken, setTaken] = useState<string | null>(null);
  const [late, setLate] = useState<string | null>(null);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => void (here.current = false);
  }, []);

  /** Reads the run until it no longer waits; `waits` = how often, and after how long. */
  async function follow(waits: readonly number[]): Promise<boolean> {
    let moved = false;
    for (const wait of waits) {
      if (wait) await new Promise((resolve) => setTimeout(resolve, wait));
      if (!here.current) return true;
      const fresh = await callApi(() => payrollApi.getRun(client, run.id));
      if (!here.current) return true;
      moved = fresh.ok && fresh.data.status !== 'REVIEWED';
      if (fresh.ok && (moved || wait === waits.at(-1))) onRun(fresh.data);
      if (moved) break;
    }
    // Only now: a returned request beside a run that still waits would read as a run that is stuck.
    onRequest();
    return moved;
  }

  return {
    isTaken: (request: ApprovalRequest) => taken === turnOf(request),
    isLate: run.status === 'REVIEWED' && late !== null && late === run.approval_request_id,
    async decided(request: ApprovalRequest, next: ApprovalRequest) {
      setTaken(turnOf(request));
      const ends = next.status !== 'IN_APPROVAL';
      if (!(await follow(ends ? LATER : [0])) && ends) setLate(request.id);
    },
    /** It did not wait for him any more, or he asks for the run again. */
    readAgain: () => void follow([0]),
  };
}
