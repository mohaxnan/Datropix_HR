import { ListFilterIcon, SearchIcon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import type { Categories } from './categories';
import { LOG_SEARCH_MAX, type LogFilters, NO_LOG_FILTERS, foldedFilters, isFiltered } from './logModel';
import type { Severities } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** How long after the last key the search starts. */
const TYPING_MS = 400;

/** The search and the filters of the log. Each choice asks at once, the search when the typing stops. */
export function LogFilterBar({ filters, categories, severities, onApply }: { filters: LogFilters; categories: Categories; severities: Severities; onApply: (next: LogFilters) => void }) {
  const { t } = useDisciplineTranslation();
  const directory = useEmployeeDirectory();
  const fieldsId = useId();
  const [typed, setTyped] = useState(filters.q);
  const [days, setDays] = useState({ from: filters.from, to: filters.to });
  const count = foldedFilters(filters);
  const [open, setOpen] = useState(count > 0);
  const wrongOrder = !!days.from && !!days.to && days.from > days.to;

  // Changed from outside (Back, "clear"): the fields follow the address.
  const [seen, setSeen] = useState(filters);
  if (seen.q !== filters.q || seen.from !== filters.from || seen.to !== filters.to) {
    setSeen(filters);
    if (typed.trim() !== filters.q) setTyped(filters.q);
    setDays({ from: filters.from, to: filters.to });
  }
  const latest = useRef({ filters, onApply });
  useEffect(() => {
    latest.current = { filters, onApply };
  });
  useEffect(() => {
    const q = typed.trim();
    if (q === latest.current.filters.q) return;
    const timer = window.setTimeout(() => latest.current.onApply({ ...latest.current.filters, q }), TYPING_MS);
    return () => window.clearTimeout(timer);
  }, [typed]);

  const setDay = (field: 'from' | 'to', value: string) => {
    const next = { ...days, [field]: value };
    setDays(next);
    if (!next.from || !next.to || next.from <= next.to) onApply({ ...filters, ...next });
  };
  // A category of the address that is not there any more stays chosen, so that it can be seen and removed.
  const known = [...new Set([...categories.items.map(({ code }) => code), ...(filters.category ? [filters.category] : [])])];

  // Those switched off too: older violations hold them.
  const levels = [...new Set([...severities.items.map(({ code }) => code), ...(filters.severity ? [filters.severity] : [])])];

  return (
    <form
      role="search"
      className="mb-4 flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (typed.trim() !== filters.q) onApply({ ...filters, q: typed.trim() });
      }}
    >
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-0 grow sm:max-w-96">
          <SearchIcon className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
          <Input
            type="search"
            name="q"
            className="ps-9"
            aria-label={t('log.search')}
            placeholder={t('log.searchPlaceholder')}
            maxLength={LOG_SEARCH_MAX}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
          />
        </div>
        <Button type="button" variant="outline" aria-expanded={open} aria-controls={fieldsId} onClick={() => setOpen(!open)}>
          <ListFilterIcon aria-hidden="true" />
          {count > 0 ? t('log.filterCount', { n: count }) : t('log.filter')}
        </Button>
        {isFiltered(filters) ? (
          <Button
            type="button"
            variant="ghost"
            onClick={() => {
              setTyped('');
              setDays({ from: '', to: '' });
              onApply({ ...NO_LOG_FILTERS, sort: filters.sort, order: filters.order });
            }}
          >
            {t('log.clear')}
          </Button>
        ) : null}
      </div>
      <div id={fieldsId} hidden={!open} className="rounded-card border border-border p-3">
        <div className="grid items-start gap-3 sm:grid-cols-2 lg:grid-cols-5">
          <Field label={t('log.category')}>
            {(control) => (
              <Select {...control} name="category" value={filters.category} onChange={(event) => onApply({ ...filters, category: event.target.value })}>
                <option value="">{t('log.anyCategory')}</option>
                {known.map((category) => (
                  <option key={category} value={category}>
                    {categories.name(category)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('severity.label')}>
            {(control) => (
              <Select {...control} name="severity" value={filters.severity} onChange={(event) => onApply({ ...filters, severity: event.target.value })}>
                <option value="">{t('log.anySeverity')}</option>
                {levels.map((severity) => (
                  <option key={severity} value={severity}>
                    {severities.name(severity)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.employee')}>
            {(control) => (
              <EmployeeSelect
                control={control}
                employees={directory.list}
                value={filters.employee}
                onChange={(employee) => onApply({ ...filters, employee })}
                placeholder={t('list.allEmployees')}
                name="employee_filter"
              />
            )}
          </Field>
          <Field label={t('log.from')} error={wrongOrder ? t('log.wrongOrder') : undefined}>
            {(control) => <Input {...control} type="date" name="from" value={days.from} onChange={(event) => setDay('from', event.target.value)} />}
          </Field>
          <Field label={t('log.to')}>
            {(control) => <Input {...control} type="date" name="to" value={days.to} onChange={(event) => setDay('to', event.target.value)} />}
          </Field>
        </div>
      </div>
    </form>
  );
}
