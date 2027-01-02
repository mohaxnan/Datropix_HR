import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import type { PayItemKind } from '../../payrollTypes';
import { useSettingsGroup } from '../settingsGroup';
import { ItemFormPage } from './ItemFormPage';
import { NEW_ITEM, itemHref } from './itemPaths';
import { type ItemTasks, usePayItemTasks } from './ItemsCard';

/**
 * The items of one kind, and the form that stands in their place: `&item=` opens that of one, or of a new one, as a page with a head
 * of its own. `page` = null: the list is shown, with the state of each for `group`.
 */
export function useItemPage(kind: PayItemKind, group?: string): { tasks: ItemTasks; page: ReactNode } {
  const tasks = usePayItemTasks(kind, group);
  const asked = new URLSearchParams(useLocationSearch()).get('item');
  const { clearMessage, hasMessage } = tasks;
  const left = useRef<string | null>(null);
  // Back from a form that changed nothing, the reader is where he was; a message and a question take the focus themselves.
  const taken = hasMessage || tasks.dialog !== null;
  useEffect(() => {
    if (asked === left.current) return;
    if (asked) clearMessage();
    else if (!taken) document.querySelector<HTMLElement>(`[data-form-of="${CSS.escape(left.current ?? '')}"]`)?.focus();
    left.current = asked;
  }, [asked, clearMessage, taken]);

  /** The code a new item got while its form is still open: the same form goes on under the address of the item. */
  const [given, setGiven] = useState<string | null>(null);
  const { keep } = useSettingsGroup();
  const onCode = useCallback(
    (code: string | null) => {
      setGiven(code);
      navigate(keep(itemHref(kind, code ?? NEW_ITEM)), { replace: true });
    },
    [kind, keep],
  );
  return { tasks, page: asked ? <ItemFormPage key={asked === given ? NEW_ITEM : asked} asked={asked} kind={kind} tasks={tasks} onCode={onCode} /> : null };
}
