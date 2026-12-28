import { ChevronLeftIcon, FileTextIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { approvalsApi } from './approvalsApi';
import { type AvailableType, CATEGORIES } from './approvalsTypes';
import { usePersonLabel, usePick } from './approvalsUi';
import { startScreen } from './ownScreen';
import { APPROVALS_PATHS, parseSubject } from './paths';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type Can = (code: string) => boolean;

/** Where a type's row leads: a built-in type's own screen, a company-defined type's generated form. */
function typeHref(type: AvailableType, subject: string | null, can: Can): string {
  return startScreen(type, subject, can) ?? APPROVALS_PATHS.requestForm(type.code, subject);
}

/** Search both languages; Arabic letters folded (أ/إ/آ → ا, ى → ي, ة → ه), no diacritics. */
function normalise(text: string): string {
  return text
    .toLowerCase()
    .replace(/[ً-ٰٟـ]/g, '')
    .replace(/[أإآ]/g, 'ا')
    .replace(/ى/g, 'ي')
    .replace(/ة/g, 'ه')
    .trim();
}

/**
 * Types offered for the way the user submits (for himself, or on behalf of `subject`). A built-in type
 * without a screen for this (payroll, end of service, discipline…, or an employee the user may not file
 * this type for) is not offered: nothing here starts it.
 */
function offeredTypes(types: readonly AvailableType[], subject: string | null, can: Can): AvailableType[] {
  return types
    .filter((type) => (subject ? type.submit_mode !== 'SELF' : type.submit_mode !== 'ON_BEHALF'))
    .filter((type) => !type.module || startScreen(type, subject, can) !== null);
}

/**
 * `/requests/new` (spec 10 §5) — find the right request quickly: search, recently used, the types grouped by
 * category (only the ones the server says the user — or the employee he submits for — may submit now).
 */
export function NewRequestPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const search = useLocationSearch();
  const subject = parseSubject(search);
  const mayOnBehalf = permissions.can(PERMISSION.approvalsSubmitOnBehalf);
  const maySubmit = permissions.can(PERMISSION.approvalsSubmit) || mayOnBehalf;
  const types = useApiLoad(() => approvalsApi.listAvailableTypes(client, subject), [client, subject]);
  const mine = useApiLoad(() => approvalsApi.listMyRequests(client, { limit: 20 }), [client]);
  const [query, setQuery] = useState('');

  if (!maySubmit) {
    return (
      <>
        <PageHeader title={t('rd.picker.title')} />
        <DeniedState />
      </>
    );
  }

  const offered = types.state.status === 'ready' ? offeredTypes(types.state.data.items, subject, permissions.can) : [];
  const needle = normalise(query);
  const matches = offered.filter(
    (type) => !needle || normalise(`${type.name_ar} ${type.name_en} ${type.description_ar ?? ''} ${type.description_en ?? ''}`).includes(needle),
  );
  // Recently used: the types of my last requests that are still offered (up to 3).
  const recentIds: string[] = [];
  if (!subject && mine.state.status === 'ready') {
    for (const request of mine.state.data.items) {
      if (!recentIds.includes(request.request_type_id) && offered.some((type) => type.id === request.request_type_id)) {
        recentIds.push(request.request_type_id);
      }
      if (recentIds.length === 3) break;
    }
  }
  const recent = recentIds.map((id) => offered.find((type) => type.id === id)!);

  const row = (type: AvailableType) => {
    const description = pick(type.description_ar ?? '', type.description_en ?? '');
    return (
      <li key={type.id}>
        <Link
          href={typeHref(type, subject, permissions.can)}
          className="flex min-h-(--control-height) items-center justify-between gap-3 rounded-input px-3 py-2 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
        >
          <span className="flex min-w-0 flex-col">
            <span className="font-medium text-foreground">{pick(type.name_ar, type.name_en)}</span>
            {description ? <span className="text-sm text-muted-foreground">{description}</span> : null}
            {type.limit_reached ? (
              <span className="text-xs text-warning-fg">
                {type.next_allowed_on ? t('rd.picker.available_from', { date: dates.civil(type.next_allowed_on) }) : t('rd.picker.one_open')}
              </span>
            ) : null}
          </span>
          <ChevronLeftIcon className="size-4 shrink-0 text-muted-foreground ltr:rotate-180" aria-hidden="true" />
        </Link>
      </li>
    );
  };

  return (
    <>
      <PageHeader title={t('rd.picker.title')} subtitle={t('rd.picker.subtitle')} />
      {mayOnBehalf ? <OnBehalfPicker subject={subject} /> : null}
      <div className="sticky top-(--topbar-height) z-10 mb-4 bg-background py-2">
        <Field label={t('rd.picker.search')}>
          {(control) => (
            <div className="relative">
              <SearchIcon className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
              <Input {...control} type="search" name="type_search" className="ps-9" value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
          )}
        </Field>
      </div>
      {types.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : types.state.status === 'failed' ? (
        <ApiFailureState failure={types.state.failure} onRetry={types.reload} />
      ) : offered.length === 0 ? (
        <EmptyState icon={FileTextIcon} title={t('requests.emptyTitle')} description={t('requests.noTypes')} />
      ) : (
        <div className="flex flex-col gap-6">
          <div role="status" aria-live="polite" className="sr-only">
            {needle ? t('rd.picker.results', { count: matches.length }) : ''}
          </div>
          {!needle && recent.length > 0 ? (
            <section aria-labelledby="rd-recent">
              <h2 id="rd-recent" className="mb-2 text-sm font-semibold text-muted-foreground">
                {t('rd.picker.recent')}
              </h2>
              <ul className="flex flex-col rounded-card border border-border bg-card">{recent.map(row)}</ul>
            </section>
          ) : null}
          {matches.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.picker.no_match')}</p> : null}
          {CATEGORIES.map((category) => {
            const items = matches.filter((type) => type.category === category);
            if (items.length === 0) return null;
            return (
              <section key={category} aria-labelledby={`rd-cat-${category}`}>
                <h2 id={`rd-cat-${category}`} className="mb-2 text-sm font-semibold text-muted-foreground">
                  {t(`rd.category.${category}`)}
                </h2>
                <ul className="flex flex-col rounded-card border border-border bg-card">{items.map(row)}</ul>
              </section>
            );
          })}
        </div>
      )}
    </>
  );
}

/** «نيابةً عن موظف»: first the employee, then the types he may get (and that allow on-behalf). */
function OnBehalfPicker({ subject }: { subject: string | null }) {
  const { t } = useApprovalsTranslation();
  const person = usePersonLabel();
  const employees = useVisibleEmployees({ activeOnly: true });
  const items = employees.state.status === 'ready' ? employees.state.data.items : [];
  return (
    <Field className="mb-4 max-w-md" label={t('rd.picker.on_behalf')} hint={t('rd.picker.on_behalf_hint')}>
      {(control) => (
        <Select
          {...control}
          name="on_behalf"
          value={subject ?? ''}
          disabled={employees.state.status === 'loading'}
          onChange={(e) => navigate(APPROVALS_PATHS.newRequest(e.target.value || null), { replace: true })}
        >
          <option value="">{t('rd.picker.for_me')}</option>
          {items.map((employee) => (
            <option key={employee.id} value={employee.id}>
              {person(employee)}
            </option>
          ))}
          {subject && !items.some((employee) => employee.id === subject) ? <option value={subject}>{subject}</option> : null}
        </Select>
      )}
    </Field>
  );
}
