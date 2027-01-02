import { FunnelIcon } from 'lucide-react';
import { type ReactNode, useMemo, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { cataloguesApi } from '@/modules/people/catalogues/cataloguesApi';
import { jobApi } from '@/modules/people/job/jobApi';
import { COMMON_NATIONALITIES, nationalityName, sortedNationalities } from '@/modules/people/nationalities';
import { ActiveFilters } from '../run/ActiveFilters';
import { FilterDrawer } from '../run/FilterDrawer';
import { type FilterOption, sorted } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { EMPLOYMENT_KINDS, INSURANCE, MOST_VALUES, NON_SAUDI, NOT_RECORDED, PAYMENT_METHODS, PEOPLE_FACTS, type PeopleFact, type PeopleFilters, unitLabels } from './peopleFilterModel';

type Options = Partial<Record<PeopleFact, readonly FilterOption[]>>;
/** What is not asked for yet has no answer. */
const notYet = () => new Promise<never>(() => undefined);

/**
 * The choices of each fact: those of the company, read once the panel is opened for the first time. A list this reader
 * may not read has no part in the panel; one that failed is said, with a way to read it again.
 */
function usePeopleOptions(legalEntityId: string, asked: boolean) {
  const { t, i18n } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const units = useApiLoad(() => (asked ? payGroupsApi.departments(client, legalEntityId) : notYet()), [client, asked, legalEntityId]);
  const places = useApiLoad(() => (asked ? jobApi.listWorkLocations(client) : notYet()), [client, asked]);
  const business = useApiLoad(() => (asked ? cataloguesApi.listBusinessUnits(client) : notYet()), [client, asked]);
  const lists = [units, places, business];
  const failed = lists.filter(({ state }) => state.status === 'failed' && state.failure.kind !== 'denied');

  const options = useMemo<Options>(() => {
    const locale = i18n.language;
    const none = { value: NOT_RECORDED, label: t('view.notRecorded') };
    /** By name, and at the end those nothing is recorded for. */
    const listed = (items: readonly FilterOption[]) => (items.length > 0 ? [...sorted(items, false, ({ label }) => label, locale), none] : []);
    const named = (item: { id: string; name_ar: string; name_en: string }, on: boolean): FilterOption => {
      const name = pick(item.name_ar, item.name_en);
      // People keep a value that was turned off on their files.
      return { value: item.id, label: on ? name : t('paySettings.people.filter.off', { name }) };
    };
    const departments = units.state.status === 'ready' ? unitLabels(units.state.data.items.map(({ id, parent_id, name_ar, name_en }) => ({ id, parent_id, name: pick(name_ar, name_en) }))) : new Map<string, string>();
    const language = locale.startsWith('ar') ? 'ar' : 'en';
    const common = new Set<string>(COMMON_NATIONALITIES);
    const countries = [...COMMON_NATIONALITIES, ...sortedNationalities(language).filter((code) => !common.has(code))];
    return {
      businessUnit: listed(business.state.status === 'ready' ? business.state.data.items.map((item) => named(item, item.active)) : []),
      department: listed([...departments].map(([value, label]) => ({ value, label }))),
      nationality: [{ value: NON_SAUDI, label: t('view.nonSaudi') }, ...countries.map((code) => ({ value: code, label: nationalityName(code, language) })), none],
      location: listed(places.state.status === 'ready' ? places.state.data.items.map((item) => named(item, item.status === 'ACTIVE')) : []),
      employmentKind: EMPLOYMENT_KINDS.map((value) => ({ value, label: t(`runSummary.kind.${value}`) })),
      insurance: INSURANCE.map((value) => ({ value, label: t(`paySettings.people.filter.insurance.${value}`) })),
      payment: PAYMENT_METHODS.map((value) => ({ value, label: t(`facts.method.${value}`) })),
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `pick` and `t` follow the language
  }, [units.state, places.state, business.state, i18n.language]);

  return {
    options,
    loading: lists.some(({ state }) => state.status === 'loading'),
    retry: failed.length > 0 ? () => failed.forEach(({ reload }) => reload()) : null,
  };
}

/** The button that filters the people of a list, and under the tools what it is filtered by; `children` = the other tools, after the button. */
export function PeopleFilter({ legalEntityId, filters, onFilters, children }: { legalEntityId: string; filters: PeopleFilters; onFilters: (next: PeopleFilters) => void; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const [asked, setAsked] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { options, loading, retry } = usePeopleOptions(legalEntityId, asked);
  const active = PEOPLE_FACTS.flatMap((fact) =>
    (filters[fact] ?? []).map((value) => ({
      key: `${fact}:${value}`,
      label: `${t(`facts.${fact}`)}: ${options[fact]?.find((option) => option.value === value)?.label ?? ''}`,
      remove: () => onFilters({ ...filters, [fact]: filters[fact]?.filter((one) => one !== value) }),
    })),
  );
  return (
    <>
      <Button
        ref={button}
        type="button"
        variant="outline"
        size={active.length > 0 ? 'default' : 'icon'}
        className="ms-auto max-md:h-11 max-md:min-w-11"
        title={t('paySettings.people.filter.button')}
        aria-haspopup="dialog"
        onClick={() => {
          setAsked(true);
          setOpen(true);
        }}
      >
        <FunnelIcon aria-hidden="true" />
        <span className="sr-only">{t('paySettings.people.filter.button')}</span>
        {active.length > 0 ? <span className="tabular-nums">{`(${active.length})`}</span> : null}
      </Button>
      {children}
      <ActiveFilters active={active} onClear={() => onFilters({})} clearLabel={t('tools.filter.clear')} button={button} />
      {open ? (
        <FilterDrawer
          title={t('paySettings.people.filter.title')}
          about={t('paySettings.people.filter.about')}
          note={
            retry ? (
              <InlineMessage tone="danger" role="alert">
                <p>{t('paySettings.people.filter.failed')}</p>
                <Button type="button" variant="outline" className="mt-2 max-md:h-11" onClick={retry}>
                  {t('landing.retry')}
                </Button>
              </InlineMessage>
            ) : loading ? (
              <p role="status" className="text-sm text-muted-foreground">
                {t('paySettings.people.filter.loading')}
              </p>
            ) : null
          }
          facts={PEOPLE_FACTS}
          folded
          filters={filters}
          options={options}
          limit={MOST_VALUES}
          onFilters={onFilters}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </>
  );
}
