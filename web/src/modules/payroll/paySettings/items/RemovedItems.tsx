import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import type { PayItem, RemovedPayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { type ReadItems, restoreItem } from './itemChanges';
import { useItemAbout, useItemName } from './itemName';
import { useTrouble } from './itemTrouble';

/** The way back of a ready item the company took off its list. `onRestored` gets it as it is now. */
export function useRestore(read: ReadItems, onRestored: (item: PayItem) => void) {
  const client = useApiClient();
  const trouble = useTrouble({});
  const [busy, setBusy] = useState<string | null>(null);
  async function restore(removed: Pick<RemovedPayItem, 'kind' | 'code'>) {
    if (busy) return;
    trouble.clear();
    setBusy(removed.code);
    const outcome = await restoreItem(client, removed, read);
    setBusy(null);
    if (outcome.kind === 'saved') onRestored(outcome.item);
    else if (outcome.kind === 'refused') trouble.setFailure(outcome.failure);
    else if (outcome.kind === 'notSaved' || outcome.kind === 'unknown') trouble.lost(outcome.kind);
  }
  return { restore, busy, trouble };
}

/** In the form of a new item: the ready ones that were taken off the list, each to be put back with one press. */
export function RemovedItems({ items, busy, onRestore }: { items: readonly RemovedPayItem[]; busy: string | null; onRestore: (item: RemovedPayItem) => void }) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
  const about = useItemAbout();
  if (items.length === 0) return null;
  return (
    <SettingsCard id="removed-items" title={t('paySettings.items.removed.title')} about={t('paySettings.items.removed.about')}>
      <ul className="flex flex-col divide-y divide-border">
        {items.map((item) => {
          const text = about.removed(item);
          return (
            <li key={item.code} className="flex items-center justify-between gap-3 py-2">
              <div className="min-w-0 text-sm">
                <p className="font-medium wrap-anywhere">{nameOf(item)}</p>
                {text ? <p className="text-muted-foreground wrap-anywhere">{text}</p> : null}
              </div>
              <Button type="button" variant="outline" size="sm" className="shrink-0 max-md:h-11" aria-busy={busy === item.code || undefined} onClick={() => onRestore(item)}>
                {t('paySettings.items.removed.restore')}
                <span className="sr-only">: {nameOf(item)}</span>
              </Button>
            </li>
          );
        })}
      </ul>
    </SettingsCard>
  );
}
