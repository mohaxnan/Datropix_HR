import { RefreshCwIcon, XIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** What of a run another person can change; equal = nothing on the page is out of date. */
const stateOf = ({ status, calculated_at, needs_recalculation, net_total }: PayrollRun) => JSON.stringify([status, calculated_at, needs_recalculation, net_total]);

/**
 * Somebody comes back to the page after another window or a break: the run is read once more, and when it is another one
 * by now the page says so and offers to read it again (T-0280 S5). It never changes the page by itself: he may be in the
 * middle of something. Closed = not said again for this change.
 */
export function RunChanged({ run, onReload }: { run: PayrollRun; onReload: (fresh: PayrollRun) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  /** What was read on return, and the state the page was in then: after a change made here it no longer counts. */
  const [found, setFound] = useState<{ fresh: PayrollRun; shown: string } | null>(null);
  const [closed, setClosed] = useState<string | null>(null);
  const shown = stateOf(run);
  const latest = useRef(shown);
  useEffect(() => {
    latest.current = shown;
  }, [shown]);
  useEffect(() => {
    let gone = false;
    async function check() {
      if (document.visibilityState !== 'visible') return;
      const before = latest.current;
      const fresh = await callApi(() => payrollApi.getRun(client, run.id));
      // No answer, or something was done here meanwhile: nothing to say.
      if (!gone && fresh.ok && latest.current === before) setFound({ fresh: fresh.data, shown: before });
    }
    const onReturn = () => void check();
    document.addEventListener('visibilitychange', onReturn);
    return () => {
      gone = true;
      document.removeEventListener('visibilitychange', onReturn);
    };
  }, [client, run.id]);

  const now = found && found.shown === shown ? stateOf(found.fresh) : shown;
  const news = found && now !== shown && now !== closed ? found.fresh : null;
  return (
    // Under an open drawer or dialog, not over it: a press on it would close what he works in.
    <div role="status" data-run-changed="" className="pointer-events-none fixed inset-x-4 bottom-20 z-40 mx-auto w-fit max-w-xl">
      {news ? (
        <div className="pointer-events-auto flex flex-wrap items-center gap-x-4 gap-y-2 rounded-input bg-primary px-4 py-2.5 text-sm text-primary-foreground shadow-lg">
          <p className="min-w-0 grow">{t('runPage.changed.text')}</p>
          <div className="flex gap-2">
            <Button type="button" variant="outline" size="sm" className="text-foreground max-md:h-11" onClick={() => onReload(news)}>
              <RefreshCwIcon aria-hidden="true" />
              {t('runPage.changed.reload')}
            </Button>
            <Button type="button" variant="ghost" size="sm" className="max-md:h-11" onClick={() => setClosed(now)}>
              <XIcon aria-hidden="true" />
              {t('runPage.changed.later')}
            </Button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
