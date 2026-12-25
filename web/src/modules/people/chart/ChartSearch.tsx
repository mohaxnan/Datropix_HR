import { SearchIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { Field, Input, InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '../paths';
import { peopleApi } from '../peopleApi';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { SEARCH_LIMIT } from './chartModel';

const SEARCH_DELAY_MS = 300;

interface Found {
  id: string;
  employee_code: string;
  full_name_ar: string;
  full_name_en: string;
}

type SearchState =
  | { status: 'idle' }
  | { status: 'searching' }
  | { status: 'failed' }
  | { status: 'ready'; items: Found[]; more: boolean };

/**
 * Find a person by name or employee number (the active employees the reader may read), then open the
 * chart from him: a link, so it works with Enter, a new tab and the browser's back button.
 */
export function ChartSearch() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [typed, setTyped] = useState('');
  const [state, setState] = useState<SearchState>({ status: 'idle' });

  useEffect(() => {
    const query = typed.trim();
    if (!query) {
      setState({ status: 'idle' });
      return;
    }
    let current = true;
    setState({ status: 'searching' });
    const timer = window.setTimeout(async () => {
      const found = await callApi(() => peopleApi.listEmployees(client, { status: 'ACTIVE', limit: SEARCH_LIMIT, q: query }));
      if (!current) return;
      setState(found.ok ? { status: 'ready', items: found.data.items, more: found.data.page.has_more } : { status: 'failed' });
    }, SEARCH_DELAY_MS);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [client, typed]);

  const said =
    state.status === 'searching'
      ? t('chart.search.searching')
      : state.status === 'ready'
        ? state.items.length === 0
          ? t('chart.search.none')
          : t(state.more ? 'chart.search.firstFound' : 'chart.search.found', { n: state.items.length })
        : '';

  return (
    <div role="search" aria-label={t('chart.search.region')} className="mb-6 flex max-w-xl flex-col gap-2">
      <Field label={t('chart.search.label')} hint={t('chart.search.hint')}>
        {(control) => (
          <div className="relative">
            <SearchIcon className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
            <Input {...control} type="search" name="person" autoComplete="off" className="ps-9" value={typed} onChange={(event) => setTyped(event.target.value)} />
          </div>
        )}
      </Field>
      <p className="text-sm text-muted-foreground" role="status" aria-live="polite">
        {said}
      </p>
      {state.status === 'failed' ? (
        <InlineMessage tone="danger" role="alert">
          {t('chart.search.failed')}
        </InlineMessage>
      ) : null}
      {state.status === 'ready' && state.items.length > 0 ? (
        <ul className="flex flex-col divide-y divide-border rounded-card border border-border bg-card" aria-label={t('chart.search.results')}>
          {state.items.map((person) => (
            <li key={person.id}>
              <Link
                href={PEOPLE_PATHS.chartPerson(person.id)}
                onClick={() => setTyped('')}
                className={cn('flex flex-wrap items-baseline justify-between gap-2 px-4 py-2 text-sm hover:bg-muted', focusRingClasses)}
              >
                <span className="font-medium text-primary">{pick(person.full_name_ar, person.full_name_en)}</span>
                <span className="text-xs text-muted-foreground">
                  <Ltr>{person.employee_code}</Ltr>
                </span>
              </Link>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
