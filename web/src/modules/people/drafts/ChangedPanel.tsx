import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { useCatalogues } from '../catalogues/useCatalogues';
import { fieldLabelKey } from '../EmployeeSections';
import { ManagerName } from '../ManagerSelect';
import { nationalityName } from '../nationalities';
import { useBilingual } from '../peopleUi';
import type { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { DraftField, DraftValues } from './draftModel';

/**
 * Somebody saved the same person meanwhile (409 DRAFT_CHANGED): says what happened and lets HR decide
 * about the fields that were changed in both places. What was typed here is already in the form.
 */
export function ChangedPanel({
  both,
  values,
  theirs,
  unsaved,
  lookups,
  onTake,
}: {
  both: readonly DraftField[];
  values: DraftValues;
  theirs: DraftValues;
  unsaved: boolean;
  lookups: ReturnType<typeof usePeopleLookups>;
  onTake: (field: DraftField) => void;
}) {
  const { t } = usePeopleTranslation();
  const label = (field: DraftField) => (field === 'with_contract' ? t('draft.contractLabel') : t(fieldLabelKey(field)));
  return (
    <InlineMessage tone="warning" role="alert" className="flex flex-col gap-3">
      <p className="font-semibold">{t('draft.changed.title')}</p>
      <p>{t(unsaved ? 'draft.changed.kept' : 'draft.changed.nothing')}</p>
      {both.length > 0 ? (
        <>
          <p>{t('draft.changed.both')}</p>
          <ul className="flex flex-col gap-3">
            {both.map((field) => (
              <li key={field} className="flex flex-wrap items-center justify-between gap-2 border-t border-warning-border pt-3">
                <div className="min-w-0 break-words">
                  <p className="font-medium">{label(field)}</p>
                  <p>
                    {t('draft.changed.mine', { value: '' })}
                    <bdi>
                      <Shown field={field} values={values} lookups={lookups} />
                    </bdi>
                  </p>
                  <p>
                    {t('draft.changed.theirs', { value: '' })}
                    <bdi>
                      <Shown field={field} values={theirs} lookups={lookups} />
                    </bdi>
                  </p>
                </div>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  aria-label={t('draft.changed.takeNamed', { field: label(field) })}
                  onClick={() => onTake(field)}
                >
                  {t('draft.changed.take')}
                </Button>
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </InlineMessage>
  );
}

/** One value as the form would show it: names instead of ids. */
function Shown({ field, values, lookups }: { field: DraftField; values: DraftValues; lookups: ReturnType<typeof usePeopleLookups> }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick, locale } = useBilingual();
  const value = values[field];
  if (field === 'with_contract') return t(value ? 'draft.changed.contractOn' : 'draft.changed.contractOff');
  if (value === '') return t('draft.changed.empty');
  switch (field) {
    case 'gender':
      return t(`gender.${value}`);
    case 'nationality':
      return nationalityName(value, locale);
    case 'id_number':
      return `${value} (${t(`idType.${values.id_type}`)})`;
    case 'contract.contract_type':
      return t(`contractType.${value}`);
    case 'legal_entity_id': {
      const entity = lookups.entity(value);
      return entity ? pick(entity.name_ar, entity.name_en) : '…';
    }
    case 'org_unit_id': {
      const unit = lookups.unit(value);
      return unit ? pick(unit.name_ar, unit.name_en) : '…';
    }
    case 'position_id': {
      const position = lookups.position(value);
      return position ? pick(position.title_ar, position.title_en) : '…';
    }
    case 'manager_id':
      return <ManagerName id={value} />;
    case 'business_unit_id':
      return <CatalogueName kind="BUSINESS_UNIT" id={value} />;
    case 'grade_id':
      return <CatalogueName kind="GRADE" id={value} />;
    case 'birth_date':
    case 'hire_date':
    case 'contract.start_date':
    case 'contract.end_date':
    case 'contract.probation_end_date':
      return dates.civil(value);
    default:
      return value;
  }
}

/** The name of a business unit or a grade (T-0249 S1), read when it shows. */
function CatalogueName({ kind, id }: { kind: 'BUSINESS_UNIT' | 'GRADE'; id: string }) {
  return useCatalogues().name(kind, id) ?? '…';
}
