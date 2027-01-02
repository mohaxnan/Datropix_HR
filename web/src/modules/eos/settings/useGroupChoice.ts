import { useCallback, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { useLeaveGuard } from '@/modules/people/drafts/useLeaveGuard';

const HOME = '/admin/settings';

/**
 * The pay group of a tab, kept in the address, and what is typed for it and not saved: another group, like any way out of the page,
 * asks first. `mark` is called by each card.
 */
export function useGroupChoice(tab: 'eos' | 'leave') {
  const asked = new URLSearchParams(useLocationSearch()).get('group');
  const [unsaved, setUnsaved] = useState<readonly string[]>([]);
  const [wanted, setWanted] = useState<string | null>(null);
  const guard = useLeaveGuard(unsaved.length > 0, HOME);
  const mark = useCallback((card: string, dirty: boolean) => setUnsaved((now) => (now.includes(card) === dirty ? now : dirty ? [...now, card] : now.filter((one) => one !== card))), []);
  const go = (id: string) => guard.goTo(`${HOME}/eos?tab=${tab}&group=${id}`);
  return {
    asked,
    mark,
    choose: (id: string) => (unsaved.length > 0 ? setWanted(id) : go(id)),
    /** For the question before something typed is lost. */
    question: {
      asking: guard.asking || wanted !== null,
      stay: () => {
        setWanted(null);
        guard.stay();
      },
      leave: () => {
        setUnsaved([]);
        if (wanted === null) return guard.leave();
        setWanted(null);
        go(wanted);
      },
    },
  };
}
