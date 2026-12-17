import { ListFilterIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { type AllFilters, NO_FILTERS, SEARCH_MAX, STATES, searchText } from './allRequests';
import { approvalsApi } from './approvalsApi';
import { usePick } from './approvalsUi';
import { useNarrow } from './designer/designerUi';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** How long after the last key the search starts. */
const TYPING_MS = 400;

/** Search and filters of the list of all requests: each change asks at once, the search when the typing stops. */
export function AllRequestsFilters({
  filters,
  filtered,
  onApply,
}: {
  filters: AllFilters;
  filtered: boolean;
  onApply: (next: AllFilters) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const narrow = useNarrow();
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const [typed, setTyped] = useState(filters.q);
  const [days, setDays] = useState({ from: filters.from, to: filters.to });
  // On a phone type and dates are folded away, so that the first request is in view.
  const [open, setOpen] = useState(!!(filters.type || filters.from || filters.to));
  const wrongOrder = !!days.from && !!days.to && days.from > days.to;

  // Changed from outside (Back, "clear"): the fields follow the address.
  const [seen, setSeen] = useState(filters);
  if (seen.q !== filters.q || seen.from !== filters.from || seen.to !== filters.to) {
    setSeen(filters);
    if (searchText(typed) !== filters.q) setTyped(filters.q);
    setDays({ from: filters.from, to: filters.to });
  }

  const latest = useRef({ filters, onApply });
  useEffect(() => {
    latest.current = { filters, onApply };
  });
  useEffect(() => {
    const q = searchText(typed);
    if (q === latest.current.filters.q) return;
    const timer = window.setTimeout(() => latest.current.onApply({ ...latest.current.filters, q }), TYPING_MS);
    return () => window.clearTimeout(timer);
  }, [typed]);

  const setDay = (field: 'from' | 'to', value: string) => {
    const next = { ...days, [field]: value };
    setDays(next);
    if (!next.from || !next.to || next.from <= next.to) onApply({ ...filters, ...next });
  };
  // A draft was never sent. A type from the address that the list does not have stays chosen.
  const known = types.state.status === 'ready' ? types.state.data.items.filter((type) => type.lifecycle !== 'DRAFT') : [];
  const options = known.map((type) => ({ code: type.code, name: pick(type.name_ar, type.name_en) }));
  if (filters.type && !options.some((option) => option.code === filters.type)) options.push({ code: filters.type, name: t('detail.otherType') });

  return (
    <form
      role="search"
      aria-label={t('all.filters')}
      className="mb-4 grid grid-cols-2 items-start gap-3 lg:grid-cols-5"
      onSubmit={(event) => {
        event.preventDefault();
        if (searchText(typed) !== filters.q) onApply({ ...filters, q: searchText(typed) });
      }}
    >
      <Field label={t('all.search')} className="max-lg:col-span-2">
        {(control) => (
          <Input
            {...control}
            type="search"
            value={typed}
            maxLength={SEARCH_MAX}
            placeholder={t('all.searchPlaceholder')}
            onChange={(event) => setTyped(event.target.value)}
          />
        )}
      </Field>
      <Field label={t('all.state')}>
        {(control) => (
          <Select {...control} value={filters.state} onChange={(event) => onApply({ ...filters, state: event.target.value as AllFilters['state'] })}>
            <option value="">{t('all.anyState')}</option>
            {STATES.map((state) => (
              <option key={state} value={state}>
                {state === 'OVERDUE' ? t('detail.overdue') : t(`status.${state}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {narrow ? (
        <Button type="button" variant="ghost" className="h-11 self-end" aria-expanded={open} onClick={() => setOpen(!open)}>
          <ListFilterIcon aria-hidden="true" />
          {t('all.more')}
        </Button>
      ) : null}
      {narrow && !open ? null : (
        <>
          <Field label={t('all.type')} className="max-sm:col-span-2">
            {(control) => (
              <Select {...control} value={filters.type} onChange={(event) => onApply({ ...filters, type: event.target.value })}>
                <option value="">{t('all.anyType')}</option>
                {options.map((option) => (
                  <option key={option.code} value={option.code}>
                    {option.name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('all.from')} error={wrongOrder ? t('all.fromAfterTo') : undefined}>
            {(control) => <Input {...control} type="date" value={days.from} onChange={(event) => setDay('from', event.target.value)} />}
          </Field>
          <Field label={t('all.to')}>
            {(control) => <Input {...control} type="date" value={days.to} onChange={(event) => setDay('to', event.target.value)} />}
          </Field>
        </>
      )}
      {filtered ? (
        <div className="col-span-full">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="max-sm:h-11"
            onClick={() => {
              setTyped('');
              setDays({ from: '', to: '' });
              onApply(NO_FILTERS);
            }}
          >
            {t('all.clear')}
          </Button>
        </div>
      ) : null}
    </form>
  );
}
