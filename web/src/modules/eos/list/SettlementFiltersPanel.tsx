import { type FormEvent, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { NationalitySelect } from '@/modules/people/NationalitySelect';
import { SHEET_STATES } from '../attendance/attendanceModel';
import { useEosTranslation } from '../useEosTranslation';
import { PlaceFilters } from './PlaceFilters';
import { PAYMENTS, type SettlementFilters, withoutPanel } from './settlementFilters';

/** The filters behind the button; they apply together. */
export function SettlementFiltersPanel({ filters, onApply, onClose }: { filters: SettlementFilters; onApply: (next: SettlementFilters) => void; onClose: () => void }) {
  const { t } = useEosTranslation();
  const [draft, setDraft] = useState(filters);
  const wrong = !!draft.from && !!draft.to && draft.to < draft.from;
  const set = (next: Partial<SettlementFilters>) => setDraft((now) => ({ ...now, ...next }));
  function apply(event: FormEvent) {
    event.preventDefault();
    if (!wrong) onApply(draft);
  }

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('adjust.close')} className="overflow-y-auto p-6">
        <form noValidate onSubmit={apply} className="flex flex-col gap-4">
          <div>
            <DialogTitle>{t('exit.filter.title')}</DialogTitle>
            <DialogDescription>{t('exit.filter.text')}</DialogDescription>
          </div>
          <Field label={t('list.by.payment')} hint={draft.payment === 'OVERDUE' ? t('list.overdueHint') : draft.payment === 'NOT_PAID' ? t('list.notPaidHint') : undefined}>
            {(control) => (
              <Select {...control} name="payment" value={draft.payment} onChange={(event) => set({ payment: event.target.value as SettlementFilters['payment'] })}>
                <option value="">{t('exit.filter.all')}</option>
                {PAYMENTS.map((key) => (
                  <option key={key} value={key}>
                    {t(`list.payment.${key}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('attendance.title')} hint={draft.attendance === 'NOT_ASKED' ? t('attendance.notAskedHint') : undefined}>
            {(control) => (
              <Select {...control} name="attendance" value={draft.attendance} onChange={(event) => set({ attendance: event.target.value as SettlementFilters['attendance'] })}>
                <option value="">{t('exit.filter.all')}</option>
                {SHEET_STATES.map((key) => (
                  <option key={key} value={key}>
                    {t(`attendance.badge.${key}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <div className="grid gap-4 sm:grid-cols-2">
            <Field label={t('exit.filter.from')}>{(control) => <Input {...control} type="date" name="from" value={draft.from} onChange={(event) => set({ from: event.target.value })} />}</Field>
            <Field label={t('exit.filter.to')} error={wrong ? t('exit.filter.toBeforeFrom') : undefined}>
              {(control) => <Input {...control} type="date" name="to" value={draft.to} onChange={(event) => set({ to: event.target.value })} />}
            </Field>
          </div>
          <PlaceFilters value={draft} onChange={set} />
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
