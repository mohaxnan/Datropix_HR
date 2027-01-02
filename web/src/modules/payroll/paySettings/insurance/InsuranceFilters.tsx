import { useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Select } from '@/components/ui/field';
import { SideDrawer } from '../../run/SideDrawer';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { FILTERS, FILTER_KEYS, type FilterKey, type Filters } from './insuranceModel';

/** Whom the list shows, one value of each fact. Nothing changes before it is applied. */
export function InsuranceFilters({ filters, onFilters, onClose }: { filters: Filters; onFilters: (next: Filters) => void; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  const [wanted, setWanted] = useState(filters);
  const apply = (next: Filters) => {
    onFilters(next);
    onClose();
  };
  const choose = (key: FilterKey, value: string) => setWanted((before) => ({ ...before, [key]: value || undefined }));
  return (
    <SideDrawer
      title={t('paySettings.insurance.filterResults')}
      onClose={onClose}
      footer={
        <>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={() => apply({})}>
            {t('tools.filter.clear')}
          </Button>
          <Button type="button" className="max-md:h-11" onClick={() => apply(wanted)}>
            {t('tools.filter.apply')}
          </Button>
        </>
      }
    >
      {FILTER_KEYS.map((key) => (
        <div key={key} className="flex flex-col gap-1.5">
          <label htmlFor={`${id}-${key}`} className="text-sm font-semibold">
            {t(`paySettings.insurance.filter.${key}`)}
          </label>
          <Select id={`${id}-${key}`} className="max-md:h-11" value={wanted[key] ?? ''} onChange={({ target }) => choose(key, target.value)}>
            <option value="">{t('paySettings.insurance.filter.all')}</option>
            {FILTERS[key].map((value) => (
              <option key={value} value={value}>
                {t(`paySettings.insurance.${key}.${value}`)}
              </option>
            ))}
          </Select>
        </div>
      ))}
    </SideDrawer>
  );
}
