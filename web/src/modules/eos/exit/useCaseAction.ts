import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure } from '@/lib/apiResult';
import { exitApi } from './exitApi';
import { type ExitCase, hasCode } from './exitModel';

/**
 * One change of an exit case: confirming, cancelling, editing. The version read goes with it, so a second try never does
 * it twice. An answer that never came is looked up in the case. `isDone`: the case as it stands is what was asked for.
 * `unsure`: an answer was lost at some point, so an earlier try may have arrived. It stays true, whatever is answered later.
 */
export function useCaseAction(exitCase: ExitCase, { onDone, onMoved }: { onDone: (now: ExitCase) => void; /** It changed meanwhile, and not into what was asked now. `maybeMine`: by an earlier try, perhaps; else by somebody else. */ onMoved: (now: ExitCase, maybeMine: boolean) => void }) {
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [unsure, setUnsure] = useState(false);
  const [doubt, setDoubt] = useState<'unknown' | 'notSaved' | null>(null);

  /** `explain` takes the refusals the caller has words for; true = said. */
  async function run(send: () => Promise<ClientResult<ExitCase>>, isDone: (now: ExitCase) => boolean, explain: (failure: ApiFailure) => boolean): Promise<void> {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(send);
    if (outcome.ok) {
      setSaving(false);
      return onDone(outcome.data);
    }
    const lost = isUnsure(outcome.failure);
    const moved = ['STALE_VERSION', 'NOT_DRAFT', 'NOT_OPEN'].some((code) => hasCode(outcome.failure, code));
    if (lost) setUnsure(true);
    const maybeMine = lost || unsure;
    if (lost || moved) {
      const now = await callApi(() => exitApi.get(client, exitCase.id));
      setSaving(false);
      if (!now.ok) setDoubt('unknown');
      // One version further and as asked: this one arrived. Anything else is another change.
      else if (maybeMine && now.data.version === exitCase.version + 1 && isDone(now.data)) onDone(now.data);
      else if (now.data.version === exitCase.version) setDoubt('notSaved');
      else {
        // What was not known is settled: the case is another one now. Two messages would contradict each other.
        setDoubt(null);
        onMoved(now.data, maybeMine);
      }
      return;
    }
    setSaving(false);
    setDoubt(null);
    if (!explain(outcome.failure)) setFailure(outcome.failure);
  }

  return { saving, failure, doubt, unsure, run };
}
