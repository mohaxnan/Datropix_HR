import { type FormEvent, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { NationalitySelect } from '@/modules/people/NationalitySelect';
import { jobApi } from '@/modules/people/job/jobApi';
import { usePeopleLookups } from '@/modules/people/usePeopleLookups';
import { useEosTranslation } from '../useEosTranslation';
import { PAYMENTS, type SettlementFilters, withoutPanel } from './settlementFilters';

type ListKey = 'entity' | 'unit' | 'position' | 'location';

/** The filters behind the button; they apply together. A list the reader may not see, or that is empty, is not offered. */
export function SettlementFiltersPanel({ filters, onApply, onClose }: { filters: SettlementFilters; onApply: (next: SettlementFilters) => void; onClose: () => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const pick = usePick();
  const lookups = usePeopleLookups();
  const places = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const [draft, setDraft] = useState(filters);
  const wrong = !!draft.from && !!draft.to && draft.to < draft.from;
  const set = (next: Partial<SettlementFilters>) => setDraft((now) => ({ ...now, ...next }));
  function apply(event: FormEvent) {
    event.preventDefault();
    if (!wrong) onApply(draft);
  }
  const choice = (key: ListKey | 'payment', options: ReadonlyArray<readonly [string, string]>, hint?: string) =>
    options.length === 0 && !draft[key] ? null : (
      <Field label={t(`list.by.${key}`)} hint={hint}>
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
  const locations = places.state.status === 'ready' ? places.state.data.items : [];
  const entities = lookups.entities.map((one) => [one.id, pick(one.name_ar, one.name_en)] as const);

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('adjust.close')} className="overflow-y-auto p-6">
        <form noValidate onSubmit={apply} className="flex flex-col gap-4">
          <div>
            <DialogTitle>{t('exit.filter.title')}</DialogTitle>
            <DialogDescription>{t('exit.filter.text')}</DialogDescription>
          </div>
          {choice('payment', PAYMENTS.map((key) => [key, t(`list.payment.${key}`)]), draft.payment === 'OVERDUE' ? t('list.overdueHint') : draft.payment === 'NOT_PAID' ? t('list.notPaidHint') : undefined)}
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label={t('exit.filter.from')}>{(control) => <Input {...control} type="date" name="from" value={draft.from} onChange={(event) => set({ from: event.target.value })} />}</Field>
            <Field label={t('exit.filter.to')} error={wrong ? t('exit.filter.toBeforeFrom') : undefined}>
              {(control) => <Input {...control} type="date" name="to" value={draft.to} onChange={(event) => set({ to: event.target.value })} />}
            </Field>
          </div>
          {entities.length > 1 || draft.entity ? choice('entity', entities) : null}
          {choice('unit', lookups.units.map((one) => [one.id, pick(one.name_ar, one.name_en ?? '')]), t('list.unitHint'))}
          {choice('position', lookups.positions.map((one) => [one.id, pick(one.title_ar, one.title_en ?? '')]))}
          {choice('location', locations.map((one) => [one.id, pick(one.name_ar, one.name_en ?? '')]))}
          <Field label={t('list.by.nationality')}>
            {(control) => <NationalitySelect {...control} emptyLabel={t('exit.filter.all')} value={draft.nationality} onChange={(event) => set({ nationality: event.target.value })} />}
          </Field>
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
