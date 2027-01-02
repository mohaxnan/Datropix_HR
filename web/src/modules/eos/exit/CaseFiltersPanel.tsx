import { type FormEvent, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { PlaceFilters } from '../list/PlaceFilters';
import { useEosTranslation } from '../useEosTranslation';
import { type CaseFilters, withoutPanel } from './caseFilters';
import { type ExitReason, INITIATORS, REASONS } from './exitModel';

const SETTLEMENT = ['NONE', 'DRAFT', 'PENDING_APPROVAL', 'CONFIRMED', 'CANCELLED'] as const;

/** The filters behind the button; they apply together. */
export function CaseFiltersPanel({ filters, onApply, onClose }: { filters: CaseFilters; onApply: (next: CaseFilters) => void; onClose: () => void }) {
  const { t } = useEosTranslation();
  const [draft, setDraft] = useState(filters);
  const wrong = !!draft.from && !!draft.to && draft.to < draft.from;
  const set = (next: Partial<CaseFilters>) => setDraft((now) => ({ ...now, ...next }));
  function apply(event: FormEvent) {
    event.preventDefault();
    if (!wrong) onApply(draft);
  }
  const choice = (key: 'reason' | 'by' | 'settlement' | 'source', options: ReadonlyArray<readonly [string, string]>) => (
    <Field label={t(`exit.filter.${key}`)}>
      {(control) => (
        <Select {...control} name={key} value={draft[key]} onChange={(event) => set({ [key]: event.target.value })}>
          <option value="">{t('exit.filter.all')}</option>
          {options.map(([value, text]) => (
            <option key={value} value={value}>
              {text}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('exit.history.close')} className="overflow-y-auto p-6">
        <form noValidate onSubmit={apply} className="flex flex-col gap-4">
          <div>
            <DialogTitle>{t('exit.filter.title')}</DialogTitle>
            <DialogDescription>{t('exit.filter.text')}</DialogDescription>
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label={t('exit.filter.from')}>{(control) => <Input {...control} type="date" name="from" value={draft.from} onChange={(event) => set({ from: event.target.value })} />}</Field>
            <Field label={t('exit.filter.to')} error={wrong ? t('exit.filter.toBeforeFrom') : undefined}>
              {(control) => <Input {...control} type="date" name="to" value={draft.to} onChange={(event) => set({ to: event.target.value })} />}
            </Field>
          </div>
          {choice('reason', (Object.keys(REASONS) as ExitReason[]).map((key) => [key, t(`exit.reason.${key}`)]))}
          {choice('by', INITIATORS.map((key) => [key, t(`exit.by.${key}`)]))}
          {choice('settlement', SETTLEMENT.map((key) => [key, t(key === 'NONE' ? 'exit.filter.noSettlement' : `status.${key}`)]))}
          {choice('source', (['RESIGNATION', 'HR'] as const).map((key) => [key, t(`exit.filter.sources.${key}`)]))}
          <PlaceFilters value={draft} onChange={set} />
          <DialogFooter>
            <Button type="button" variant="outline" className="max-md:h-11" onClick={() => onApply(withoutPanel(filters))}>
              {t('exit.filter.clear')}
            </Button>
            <Button type="submit" className="max-md:h-11">
              {t('exit.filter.apply')}
            </Button>
          </DialogFooter>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
