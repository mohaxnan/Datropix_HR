import { DownloadIcon, EyeIcon, FunnelIcon, ReceiptTextIcon, SearchIcon, UserRoundIcon, UsersIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { usePayGroupRoles } from '@/lib/payGroupRoles';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { nationalityName } from '@/modules/people/nationalities';
import { reportsApi } from '@/modules/reports/reportsApi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PersonCell, cellClasses, headClasses } from '../../payGroups/peopleUi';
import { payrollApi } from '../../payrollApi';
import type { InsurancePerson } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useSearchedPages } from '../useSearchedPages';
import { InsuranceFilters } from './InsuranceFilters';
import { InsurancePersonDrawer } from './InsurancePersonDrawer';
import { type Filters, byWeight, countOf, exportsOnly, percent, rowKey, severalMonths, sourceOf, toneOf, twiceIn } from './insuranceModel';

/** The most characters the server searches for. */
const SEARCH_MAX = 100;
/** Each column with the least width it is read at. */
const COLUMNS = [
  ['employee', 'min-w-44'],
  ['id', 'min-w-28'],
  ['nationality', 'min-w-22'],
  ['age', 'min-w-14'],
  ['regime', 'min-w-36'],
  ['employer', 'min-w-20'],
  ['employee_rate', 'min-w-20'],
  ['total', 'min-w-18'],
  ['source', 'min-w-18'],
  ['issues', 'min-w-38'],
] as const;
/** The source of the figures is a sign in the row; the line over the table says both in words. */
const SOURCES = [
  ['source.PAYSLIP', ReceiptTextIcon],
  ['source.RECORD', UserRoundIcon],
] as const;

type Problem = { tooMany: true } | { failure: ApiFailure };

/** Who is paid, and what the social insurance takes of each in the month his pay group runs next (T-0291 S-B). The month is named in his details, and in the rows when they stand in different ones. */
export function InsurancePeople({ ratesHref }: { ratesHref: string | null }) {
  const { t, i18n } = usePayrollTranslation();
  const say = (key: string) => t(`paySettings.insurance.${key}`);
  const client = useApiClient();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const roles = usePayGroupRoles();
  const only = exportsOnly(can, roles.state.status === 'ready' ? roles.state.groups : []);
  const mayExport = only === null || only.groups.length > 0;
  /** The groups whose people are in the report, when it does not have everybody of the list. */
  const reported = only?.partly && mayExport ? new Intl.ListFormat(i18n.language, { type: 'conjunction' }).format(only.groups.map(({ name_ar, name_en }) => pick(name_ar, name_en ?? ''))) : null;
  const [entity, setEntity] = useState('');
  const [filters, setFilters] = useState<Filters>({});
  const [filtering, setFiltering] = useState(false);
  const [shown, setShown] = useState<InsurancePerson | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [saved, setSaved] = useState(false);
  const mayEntities = can(PERMISSION.companyRead);
  // A list that cannot be read leaves only its filter out.
  const entities = useApiLoad(() => (mayEntities ? reportsApi.legalEntities(client) : new Promise<never>(() => undefined)), [client, mayEntities]);
  const companies = entities.state.status === 'ready' && entities.state.data.items.length > 1 ? entities.state.data.items : [];

  const wanted = { legal_entity_id: entity || undefined, ...filters };
  const list = useSearchedPages((query) => payrollApi.insurancePeople(client, { ...wanted, ...query }), [client, JSON.stringify(wanted)]);
  const { state, people, more } = list;
  const twice = twiceIn(people);
  const months = severalMonths(people);
  const set = countOf(filters);
  const narrowed = set > 0 || entity !== '';
  const nameOf = ({ employee }: InsurancePerson) => pick(employee.full_name_ar, employee.full_name_en);
  const entityOf = (id: string) => {
    const found = companies.find((one) => one.id === id);
    return found ? pick(found.name_ar, found.name_en) : null;
  };
  const clearFilters = () => {
    setFilters({});
    setEntity('');
  };

  async function download() {
    setProblem(null);
    setSaved(false);
    setBusy(true);
    // The file is of the list on screen.
    const outcome = await callApi<unknown>(() => payrollApi.insurancePeopleXlsx(client, { ...wanted, q: list.search || undefined }));
    setBusy(false);
    if (outcome.ok) {
      saveBlob('social-insurance-employees.xlsx', outcome.data as Blob);
      setSaved(true);
    } else setProblem(outcome.failure.details.some(({ code }) => code === 'TOO_MANY_ROWS') ? { tooMany: true } : { failure: outcome.failure });
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-2.5">
        <div className="relative min-w-0 grow basis-40 sm:max-w-60">
          <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4.5" aria-hidden="true" />
          <Input type="search" className="ps-10" maxLength={SEARCH_MAX} aria-label={t('groups.place.search')} placeholder={t('paySettings.people.search')} value={list.typed} onChange={({ target }) => list.setTyped(target.value)} />
        </div>
        {companies.length > 0 ? (
          <Select className="w-auto max-w-full min-w-40 max-md:h-11" aria-label={say('details.entity')} value={entity} onChange={({ target }) => setEntity(target.value)}>
            <option value="">{say('allEntities')}</option>
            {companies.map(({ id }) => (
              <option key={id} value={id}>
                {entityOf(id)}
              </option>
            ))}
          </Select>
        ) : null}
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setFiltering(true)}>
          <FunnelIcon aria-hidden="true" />
          {t('paySettings.insurance.filterResults')}
          {set > 0 ? (
            <Badge tone="info">
              <span className="sr-only">{t('paySettings.insurance.filtersOn', { n: set })}</span>
              <span aria-hidden="true">{set}</span>
            </Badge>
          ) : null}
        </Button>
        {narrowed ? (
          <Button type="button" variant="ghost" className="text-danger-fg max-md:h-11" onClick={clearFilters}>
            {say('clearFilters')}
          </Button>
        ) : null}
        {mayExport ? (
          <Button type="button" className="ms-auto max-md:h-11" aria-disabled={busy || undefined} aria-busy={busy || undefined} onClick={() => (busy ? undefined : void download())}>
            <DownloadIcon aria-hidden="true" />
            {say(busy ? 'downloading' : 'download')}
          </Button>
        ) : null}
      </div>
      {reported ? <p className="text-sm text-muted-foreground">{t('paySettings.insurance.reportPart', { groups: reported })}</p> : null}
      <div role="status" className="empty:hidden">
        {saved ? <InlineMessage tone="success">{reported ? t('paySettings.insurance.downloadedPart', { groups: reported }) : say('downloaded')}</InlineMessage> : null}
      </div>
      {problem ? (
        <InlineMessage tone="danger" role="alert">
          {say('tooMany' in problem ? 'tooMany' : problem.failure.kind === 'denied' ? 'downloadDenied' : 'downloadFailed')}
        </InlineMessage>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={list.reload} headingLevel={2} />
      ) : people.length === 0 ? (
        list.search ? (
          <EmptyState icon={SearchIcon} headingLevel={2} title={t('paySettings.insurance.noMatch.title', { text: list.search })} description={say('noMatch.about')} action={<Button type="button" variant="outline" className="max-md:h-11" onClick={() => list.setTyped('')}>{say('noMatch.clear')}</Button>} />
        ) : narrowed ? (
          <EmptyState icon={FunnelIcon} headingLevel={2} title={say('noneFiltered')} description={say('noMatch.about')} action={<Button type="button" variant="outline" className="max-md:h-11" onClick={clearFilters}>{say('clearFilters')}</Button>} />
        ) : (
          <EmptyState icon={UsersIcon} headingLevel={2} title={say('empty.title')} description={say('empty.about')} />
        )
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 text-sm text-muted-foreground">
            <p role="status">{t('paySettings.people.shownOf', { n: people.length, total: list.total })}</p>
            <dl className="flex flex-wrap items-center gap-x-4 gap-y-1">
              <dt>{say('column.source')}</dt>
              {SOURCES.map(([key, Icon]) => (
                <dd key={key} className="flex items-center gap-1.5">
                  <Icon aria-hidden="true" className="size-4 shrink-0" />
                  {say(key)}
                </dd>
              ))}
            </dl>
          </div>
          <TableRegion label={say('tab.people')} className="max-h-150 overflow-auto bg-card">
            <table className="w-full text-sm">
              <caption className="sr-only">{say('tab.people')}</caption>
              <thead className="sticky top-0 z-10 bg-table-head">
                <tr>
                  {COLUMNS.map(([key, width]) => (
                    <th key={key} scope="col" className={`${headClasses} ${width}`}>{say(`column.${key}`)}</th>
                  ))}
                  <th scope="col" className="sticky end-0 w-14 border-s border-border bg-table-head">
                    <span className="sr-only">{say('view')}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {people.map((person) => {
                  const [worst, ...others] = byWeight(person.issues);
                  return (
                    <tr key={rowKey(person)} className="group border-t border-border hover:bg-accent">
                      <PersonCell name={nameOf(person)} code={person.employee.employee_code} about={months || twice.has(person.employee.id) ? monthLabel(person.month) : undefined} />
                      <td className={cellClasses}>{person.id_number ? <bdi dir="ltr" className="tabular-nums">{person.id_number}</bdi> : '—'}</td>
                      <td className={cellClasses}>{nationalityName(person.nationality, i18n.language.startsWith('ar') ? 'ar' : 'en')}</td>
                      <td className={`${cellClasses} tabular-nums`}>{person.age ?? '—'}</td>
                      <td className={cellClasses}>{say(`regime.${person.regime}`)}</td>
                      <td className={`${cellClasses} tabular-nums`}>{percent(person.employer_rate_bp)}</td>
                      <td className={`${cellClasses} tabular-nums`}>{percent(person.employee_rate_bp)}</td>
                      <td className={`${cellClasses} tabular-nums`}>{percent(person.total_rate_bp)}</td>
                      <td className={cellClasses}>
                        <Source of={sourceOf(person)} />
                      </td>
                      <td className={cellClasses}>
                        {worst ? (
                          <span className="flex flex-wrap items-center gap-1.5">
                            <Badge tone={toneOf(worst)}>
                              <span className="py-0.5 whitespace-normal">{say(`issue.${worst}`)}</span>
                            </Badge>
                            {others.length > 0 ? <span className="text-xs text-muted-foreground">{t('paySettings.insurance.moreIssues', { n: others.length })}</span> : null}
                          </span>
                        ) : (
                          '—'
                        )}
                      </td>
                      <td className="sticky end-0 border-s border-border bg-card px-1.5 text-center group-hover:bg-accent">
                        <Button type="button" size="icon" variant="ghost" className="max-md:size-11" aria-haspopup="dialog" title={say('view')} aria-label={t('paySettings.insurance.viewOne', { name: nameOf(person) })} onClick={() => setShown(person)}>
                          <EyeIcon aria-hidden="true" />
                        </Button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            {more ? <More key={people.length} state={more.state} onShow={more.show} /> : null}
          </TableRegion>
        </>
      )}
      {filtering ? <InsuranceFilters filters={filters} onFilters={setFilters} onClose={() => setFiltering(false)} /> : null}
      {shown ? <InsurancePersonDrawer person={shown} entity={entityOf(shown.legal_entity_id)} ratesHref={ratesHref} onClose={() => setShown(null)} /> : null}
    </div>
  );
}

/** Where the figures of a row come from: a sign, with its words for the pointer and for who hears the page. */
function Source({ of }: { of: (typeof SOURCES)[number][0] }) {
  const { t } = usePayrollTranslation();
  const words = t(`paySettings.insurance.${of}`);
  const Icon = SOURCES.find(([key]) => key === of)![1];
  return (
    <span title={words} className="inline-flex size-6 items-center justify-center">
      <Icon aria-hidden="true" className="size-4.5" />
      <span className="sr-only">{words}</span>
    </span>
  );
}

/** The end of the list: the next page is read when it comes into sight, and by the button after a failure. */
function More({ state, onShow }: { state: 'idle' | 'loading' | 'failed'; onShow: () => void }) {
  const { t } = usePayrollTranslation();
  const end = useRef<HTMLDivElement>(null);
  const show = useRef(onShow);
  useEffect(() => {
    show.current = onShow;
  });
  useEffect(() => {
    if (!end.current || typeof IntersectionObserver === 'undefined') return;
    // Once for each page: after a failure the button asks again.
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some(({ isIntersecting }) => isIntersecting)) return;
      seen.disconnect();
      show.current();
    });
    seen.observe(end.current);
    return () => seen.disconnect();
  }, []);
  return (
    <div ref={end} className="sticky start-0 flex flex-wrap items-center gap-3 border-t border-border p-3.5 text-sm text-muted-foreground">
      <p role="status" className="empty:hidden">
        {state === 'failed' ? t('paySettings.people.moreFailed') : null}
      </p>
      <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={state === 'loading' || undefined} onClick={onShow}>
        {t(state === 'loading' ? 'paySettings.people.loadingMore' : 'paySettings.people.showMore')}
      </Button>
    </div>
  );
}
