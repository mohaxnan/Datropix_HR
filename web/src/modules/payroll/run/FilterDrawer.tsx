import { useState } from 'react';
import { Button } from '@/components/ui/button';
import type { FilterCheck } from '../RunTableView';
import { FILTER_FACTS, type FilterFact, type FilterOptions, type Filters } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { CheckRow, DrawerSection } from './drawerParts';
import { SideDrawer } from './SideDrawer';

/**
 * Whom the table, or the figures above it (`title`, `about`), show (T-0278 S4): of one fact any of the ticked values is enough, and everything ticked counts
 * together. It is about all people of the run, not one page of them, and nothing changes before it is applied.
 */
export function FilterDrawer({ title, about, filters, options, limit, onFilters, checks = [], onClose }: { title?: string; about?: string; filters: Filters; options: FilterOptions; /** As many values of one fact as can be asked for; a choice may hold several, with a comma between them. */ limit?: number; onFilters: (next: Filters) => void; checks?: readonly FilterCheck[]; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const [wanted, setWanted] = useState(filters);
  const [on, setOn] = useState<ReadonlySet<string>>(() => new Set(checks.filter((check) => check.on).map(({ name }) => name)));
  const apply = (next: Filters, ticked: ReadonlySet<string>) => {
    onFilters(next);
    for (const check of checks) if (check.on !== ticked.has(check.name)) check.set(ticked.has(check.name));
    onClose();
  };
  const tick = (fact: FilterFact, value: string, ticked: boolean) =>
    setWanted((prev) => ({ ...prev, [fact]: ticked ? [...(prev[fact] ?? []), value] : (prev[fact] ?? []).filter((one) => one !== value) }));
  const sizeOf = (value: string) => value.split(',').length;
  const fits = (fact: FilterFact, value: string) => limit === undefined || (wanted[fact] ?? []).reduce((sum, one) => sum + sizeOf(one), sizeOf(value)) <= limit;
  const isFull = (fact: FilterFact) => options[fact]?.some(({ value }) => !wanted[fact]?.includes(value) && !fits(fact, value)) ?? false;
  return (
    <SideDrawer
      title={title ?? t('tools.filter.title')}
      description={about}
      onClose={onClose}
      footer={
        <>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={() => apply({}, new Set())}>
            {t('tools.filter.clear')}
          </Button>
          <Button type="button" className="max-md:h-11" onClick={() => apply(wanted, on)}>
            {t('tools.filter.apply')}
          </Button>
        </>
      }
    >
      <div className="border-b border-border pb-3 empty:hidden">
        {checks.map(({ name, label, off }) => (
          <CheckRow
            key={name}
            name={name}
            label={label}
            hint={off}
            fixed={!!off}
            checked={on.has(name)}
            onChange={(ticked) => setOn((prev) => new Set(ticked ? [...prev, name] : [...prev].filter((one) => one !== name)))}
          />
        ))}
      </div>
      {FILTER_FACTS.map((fact) =>
        options[fact]?.length ? (
          <DrawerSection key={fact} title={t(`facts.${fact}`)} startsOpen>
            <div role="group" aria-label={t(`facts.${fact}`)}>
              {isFull(fact) ? (
                <p role="status" className="text-sm text-muted-foreground">
                  {t('tools.filter.limit', { max: limit })}
                </p>
              ) : null}
              {options[fact].map(({ value, label }) => {
                const checked = wanted[fact]?.includes(value) ?? false;
                return <CheckRow key={value} name={`filter-${fact}`} label={label} checked={checked} fixed={!checked && !fits(fact, value)} onChange={(ticked) => tick(fact, value, ticked)} />;
              })}
            </div>
          </DrawerSection>
        ) : null,
      )}
    </SideDrawer>
  );
}
