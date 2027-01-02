import { useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { eosApi } from './eosApi';
import type { Settlement } from './eosTypes';

/**
 * The settlement of the page as it stands now. The answer of a change does not say everything: what is worked out at reading (months
 * still owed, the review of the last days, several warnings) is empty in it. So it is shown, and the settlement is read again at once.
 */
export function useSettlementNow(opened: Settlement | null) {
  const client = useApiClient();
  const [local, setLocal] = useState<{ now: Settlement; rest: 'known' | 'reading' | 'unread' } | null>(null);
  /** Only the answer to the newest question counts. */
  const turn = useRef(0);
  const mine = local && local.now.id === opened?.id ? local : null;

  function read(now: Settlement) {
    turn.current += 1;
    setLocal({ now, rest: 'known' });
  }
  async function changed(next: Settlement) {
    const asked = ++turn.current;
    setLocal({ now: next, rest: 'reading' });
    const fresh = await callApi(() => eosApi.get(client, next.id));
    if (asked === turn.current) setLocal(fresh.ok ? { now: fresh.data, rest: 'known' } : { now: next, rest: 'unread' });
  }
  return {
    settlement: mine?.now ?? opened,
    /** `reading`, `unread`: what is worked out at reading is not known. */
    rest: mine?.rest ?? 'known',
    /** It was read on its own. */
    read,
    /** It is the answer of a change. */
    changed: (next: Settlement) => void changed(next),
    /** Back to what the page reads anew. */
    forget() {
      turn.current += 1;
      setLocal(null);
    },
  };
}
