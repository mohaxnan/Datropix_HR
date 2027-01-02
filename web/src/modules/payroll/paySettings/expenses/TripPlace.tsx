import { ChevronDownIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select, focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import type { TripCity } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { AMOUNTS, MAX_TRAVEL_DAYS, type PlaceDraft, type PlaceField, totalOf } from './tripPolicy';

/** One destination in the form of a trip policy; folded it shows its city and its total. */
export function TripPlace({
  id,
  place,
  name,
  fixed,
  cities,
  loading,
  errors,
  open,
  disabled,
  onOpen,
  onChange,
  onRemove,
  onNewCity,
}: {
  id: string;
  place: PlaceDraft;
  /** Of its city; empty while none is chosen. */
  name: string;
  /** It is saved with this city: another city is another destination. */
  fixed: boolean;
  /** Those no other destination of the policy has. */
  cities: readonly TripCity[];
  loading: boolean;
  errors: Partial<Record<PlaceField, string>>;
  open: boolean;
  disabled: boolean;
  onOpen: (open: boolean) => void;
  onChange: (next: Partial<PlaceDraft>) => void;
  onRemove: () => void;
  onNewCity: () => void;
}) {
  const { t } = usePayrollTranslation();
  const title = name || t('paySettings.expenses.trip.newPlace');
  const total = totalOf(place);
  const error = (field: PlaceField) => (errors[field] ? t(errors[field], { max: MAX_TRAVEL_DAYS }) : undefined);
  return (
    <div id={id} role="group" aria-label={title} className="rounded-card border border-border">
      <div className="flex items-center gap-1 pe-2">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={`${id}-body`}
          onClick={() => onOpen(!open)}
          className={cn('flex min-h-11 min-w-0 grow items-center gap-2.5 rounded-card px-3.5 py-2 text-start text-sm', focusRingClasses)}
        >
          <ChevronDownIcon className={cn('size-4.5 shrink-0', !open && '-rotate-90 rtl:rotate-90')} aria-hidden="true" />
          <span className="min-w-0 grow font-semibold wrap-anywhere">{title}</span>
          {open || total === null ? null : <Sar halalas={total} unit />}
        </button>
        <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={t('paySettings.expenses.trip.delete')} disabled={disabled} onClick={onRemove}>
          <Trash2Icon aria-hidden="true" />
          <span className="sr-only">{t('paySettings.expenses.trip.removePlace', { city: title })}</span>
        </Button>
      </div>
      <div id={`${id}-body`} hidden={!open} className="border-t border-border px-3.5 py-3.5">
        <div className="grid gap-x-4 gap-y-3.5 sm:grid-cols-2">
          {fixed ? null : (
            <div className="flex flex-col items-start gap-2 sm:col-span-2">
              <Field label={t('paySettings.expenses.trip.place.cityChoice')} required error={error('city')} className="w-full">
                {(control) => (
                  <Select {...control} name="city" value={place.city} disabled={disabled || loading} onChange={({ target }) => onChange({ city: target.value })}>
                    {place.city ? null : <option value="">{t(loading ? 'paySettings.expenses.trip.city.loading' : 'paySettings.expenses.trip.city.choose')}</option>}
                    {cities.map((city) => (
                      <option key={city.id} value={city.id}>
                        {city.name}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
              <Button type="button" variant="ghost" size="sm" className="max-md:h-11" disabled={disabled || loading} onClick={onNewCity}>
                <PlusIcon aria-hidden="true" />
                {t('paySettings.expenses.trip.city.add')}
              </Button>
            </div>
          )}
          <Field label={t('paySettings.expenses.trip.place.days')} error={error('days')}>
            {(control) => <Input {...control} name="days" inputMode="numeric" dir="ltr" className="text-end" value={place.days} disabled={disabled} onChange={({ target }) => onChange({ days: target.value })} />}
          </Field>
          {AMOUNTS.map((field) => (
            <Field key={field} label={t(`paySettings.expenses.trip.place.${field}Sar`)} error={error(field)}>
              {(control) => <Input {...control} name={field} inputMode="decimal" dir="ltr" className="text-end" value={place[field]} disabled={disabled} onChange={({ target }) => onChange({ [field]: target.value })} />}
            </Field>
          ))}
        </div>
        <p role="status" className="mt-3.5 flex flex-wrap items-center justify-between gap-2 rounded-input bg-muted px-3.5 py-2 text-sm">
          <span className="text-muted-foreground">{t('paySettings.expenses.trip.place.total')}</span>{' '}
          <span className="font-semibold">{total === null ? '—' : <Sar halalas={total} unit />}</span>
        </p>
        <p className="mt-1.5 text-xs text-muted-foreground">{t('paySettings.expenses.trip.place.totalAbout')}</p>
        {/* Saved as it is: a company may pay nothing there, but not without knowing it. */}
        {total === 0 && place.city ? <p role="status" className="mt-1.5 text-xs text-warning-fg">{t('paySettings.expenses.trip.place.nothing')}</p> : null}
      </div>
    </div>
  );
}
