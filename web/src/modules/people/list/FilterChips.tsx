import { XIcon } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import type { CatalogueKind } from '../catalogues/cataloguesModel';
import { useAreas } from '../catalogues/useAreas';
import { useCatalogues } from '../catalogues/useCatalogues';
import { conditionsFromText } from '../fields/fieldsModel';
import type { GroupSummary } from '../groups/groupsApi';
import { jobApi } from '../job/jobApi';
import { type Chip, type EmployeeFilters, chipKey, chipsOf, withinDays } from '../listModel';
import { ManagerName } from '../ManagerSelect';
import { nationalityName } from '../nationalities';
import { useBilingual } from '../peopleUi';
import type { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';

/** The name of a work location, read when its chip shows. */
function WorkLocationName({ id }: { id: string }) {
  const client = useApiClient();
  const { pick } = useBilingual();
  const { state } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const place = state.status === 'ready' ? state.data.items.find((one) => one.id === id) : undefined;
  return place ? pick(place.name_ar, place.name_en) : '…';
}

/** The name of a business unit or a grade (T-0249 S1), read when its chip shows. */
function CatalogueName({ kind, id }: { kind: CatalogueKind; id: string }) {
  return useCatalogues().name(kind, id) ?? '…';
}

/** The name of an area (T-0249 S2), read when its chip shows. */
function AreaName({ id }: { id: string }) {
  return useAreas().name(id) ?? '…';
}

/** The name of a chip's filter (also the name in its remove button) and what it is set to. */
function useChipText(filters: EmployeeFilters, lookups: ReturnType<typeof usePeopleLookups>, groups: readonly GroupSummary[]) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick, locale } = useBilingual();
  const named = (item: { name_ar: string; name_en: string } | null | undefined) => (item ? pick(item.name_ar, item.name_en) : null);
  const range = (from: string, to: string) =>
    from && to
      ? t('list.chips.range', { from: dates.civil(from), to: dates.civil(to) })
      : from
        ? t('list.chips.fromOnly', { from: dates.civil(from) })
        : t('list.chips.toOnly', { to: dates.civil(to) });

  return (chip: Chip): { name: string; value: ReactNode } => {
    if (chip.kind === 'card') return { name: t(`list.cards.${chip.card}`), value: null };
    switch (chip.name) {
      case 'legal_entity_id':
        return { name: t('list.legalEntity'), value: named(lookups.entity(filters.legal_entity_id)) };
      case 'org_unit_id':
        return { name: t('list.orgUnit'), value: named(lookups.unit(filters.org_unit_id)) };
      case 'employment_state':
        return { name: t('list.state.label'), value: t(`list.state.${filters.employment_state}`) };
      case 'status':
        return { name: t('list.fileStatus'), value: t(`status.${filters.status}`) };
      case 'position_id': {
        const position = lookups.position(filters.position_id);
        return { name: t('list.col.POSITION'), value: position ? pick(position.title_ar, position.title_en) : null };
      }
      case 'manager_id':
        return { name: t('list.reportsTo'), value: <ManagerName id={filters.manager_id} /> };
      case 'work_location_id':
        return { name: t('list.col.WORK_LOCATION'), value: <WorkLocationName id={filters.work_location_id} /> };
      case 'business_unit_id':
        return { name: t('list.col.BUSINESS_UNIT'), value: <CatalogueName kind="BUSINESS_UNIT" id={filters.business_unit_id} /> };
      case 'grade_id':
        return { name: t('list.col.GRADE'), value: <CatalogueName kind="GRADE" id={filters.grade_id} /> };
      case 'area_id':
        return { name: t('list.col.AREA'), value: <AreaName id={filters.area_id} /> };
      case 'nationality':
        return { name: t('list.col.NATIONALITY'), value: nationalityName(filters.nationality, locale) };
      case 'contract_end_from':
        return { name: t('list.contractEnd'), value: range(filters.contract_end_from, filters.contract_end_to) };
      case 'document_expiry': {
        const how = t(`list.filter.documents.${filters.document_expiry}`);
        const which = t(`list.filter.whichDocument.${filters.expiry_document || 'ANY'}`);
        return { name: t('list.filter.documents.label'), value: t('list.chips.documentsDetail', { how, which, days: withinDays(filters) }) };
      }
      case 'payment_details':
        return { name: t('list.filter.payment.label'), value: t(`list.filter.payment.${filters.payment_details}`) };
      case 'contract_type':
        return { name: t('list.filter.contractType'), value: t(`contractType.${filters.contract_type}`) };
      case 'hire_date_from':
        return { name: t('list.filter.hireDate'), value: range(filters.hire_date_from, filters.hire_date_to) };
      case 'group_id':
        return { name: t('list.filter.group'), value: named(groups.find((group) => group.id === filters.group_id)) };
      case 'user_account':
        return { name: t('list.filter.account.label'), value: t(`list.filter.account.${filters.user_account}`) };
      case 'custom_filters':
        return { name: t('list.chips.fieldConditions'), value: String(conditionsFromText(filters.custom_filters).length) };
    }
  };
}

/**
 * One removable chip per filter that is set (W1 §4). After a removal the focus goes to the next chip,
 * else to `afterLast` («مسح التصفية», else the search box).
 */
export function FilterChips({
  filters,
  lookups,
  groups,
  onRemove,
  afterLast,
}: {
  filters: EmployeeFilters;
  lookups: ReturnType<typeof usePeopleLookups>;
  groups: readonly GroupSummary[];
  onRemove: (chip: Chip) => void;
  afterLast: () => void;
}) {
  const { t } = usePeopleTranslation();
  const text = useChipText(filters, lookups, groups);
  const chips = chipsOf(filters);
  const list = useRef<HTMLUListElement>(null);
  const [focusNext, setFocusNext] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    if (focusNext === undefined) return;
    const target = focusNext ? list.current?.querySelector<HTMLElement>(`[data-chip="${focusNext}"]`) : null;
    if (target) target.focus();
    else afterLast();
    setFocusNext(undefined);
  }, [focusNext, afterLast]);

  if (chips.length === 0) return null;
  return (
    <ul ref={list} aria-label={t('list.chips.label')} className="flex flex-wrap items-center gap-2">
      <li aria-hidden="true" className="text-sm text-muted-foreground">
        {t('list.chips.label')}:
      </li>
      {chips.map((chip, index) => {
        const { name, value } = text(chip);
        const next = chips[index + 1] ?? null;
        return (
          <li key={chipKey(chip)} className="inline-flex items-center gap-1 rounded-badge border border-border bg-muted ps-3 pe-1 text-sm">
            <span>{value === null ? name : t('list.chips.value', { name, value: '' })}{value === null ? null : <bdi>{value}</bdi>}</span>
            <button
              type="button"
              data-chip={chipKey(chip)}
              aria-label={t('list.chips.remove', { name })}
              onClick={() => {
                onRemove(chip);
                setFocusNext(next ? chipKey(next) : null);
              }}
              className="inline-flex size-11 items-center justify-center rounded-input text-muted-foreground outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring md:size-7"
            >
              <XIcon className="size-3.5" aria-hidden="true" />
            </button>
          </li>
        );
      })}
    </ul>
  );
}
