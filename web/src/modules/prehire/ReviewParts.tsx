import { CircleCheckIcon, CircleDashedIcon, PencilLineIcon, UserPenIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import type { DependantInput, EmergencyContactInput, QualificationInput } from '@/modules/people/file/fileApi';
import { nationalityName } from '@/modules/people/nationalities';
import { Badge, Ltr, NotSet, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import type { PrehireData, PrehireReview, PrehireSection } from './prehireApi';
import { LTR_CODES, type ListCode, LIST_CODES, type SpaceErrors, type SpaceValues, codeOfPath, fieldsOf, spaceValues, toPrehireData, validateSpace } from './prehireModel';
import { type SectionLook, codesOf, compareWithDraft, valueOf } from './reviewModel';
import { AddressFields, ItemLine, ListPart, type SpaceForm, ValueFields } from './SpaceParts';

/** One value of a submission as HR reads it; "—" when it is empty. */
export function FieldValue({ code, data }: { code: string; data: PrehireData }) {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  const dates = useDateFormatters();
  const value = valueOf(data, code);
  if (value === null) return <NotSet />;
  if ((LIST_CODES as readonly string[]).includes(code)) {
    const items = value as ReadonlyArray<EmergencyContactInput | DependantInput | QualificationInput>;
    return (
      <ul className="flex flex-col gap-1">
        {items.map((item, index) => (
          <li key={index} className="rounded-input border border-border px-3 py-1.5">
            <ItemLine code={code as ListCode} item={item} />
          </li>
        ))}
      </ul>
    );
  }
  if (code === 'birth_date') return <>{dates.recorded(data.birth_date!)}</>;
  if (code === 'nationality') return <>{nationalityName(String(value), locale)}</>;
  if (code === 'gender') return <>{t(`gender.${String(value)}`)}</>;
  if (code === 'national_address') {
    const address = data.national_address!;
    const join = (...parts: Array<string | null | undefined>) => parts.filter(Boolean).join(' ');
    const lines = [join(address.building_no, address.street), address.district ?? '', join(address.city, address.postal_code, address.additional_no && `- ${address.additional_no}`)];
    return (
      <span className="flex flex-col">
        {address.short_address ? (
          <span>
            {t('file.home.field.short_address')}: <Ltr>{address.short_address}</Ltr>
          </span>
        ) : null}
        {lines.filter(Boolean).map((line) => (
          <span key={line}>{line}</span>
        ))}
      </span>
    );
  }
  if (code === 'home_country_address') {
    const address = data.home_country_address!;
    return (
      <span className="flex flex-col">
        <span>{[nationalityName(address.country, locale), address.city].filter(Boolean).join(' · ')}</span>
        <span className="whitespace-pre-line">{address.address}</span>
      </span>
    );
  }
  return LTR_CODES.has(code) ? <Ltr>{String(value)}</Ltr> : <>{String(value)}</>;
}

const LOOK: Readonly<Record<SectionLook, { tone: 'success' | 'info' | 'muted' | 'warning'; icon: typeof CircleCheckIcon }>> = {
  OPEN: { tone: 'muted', icon: CircleDashedIcon },
  ACCEPTED: { tone: 'success', icon: CircleCheckIcon },
  ACCEPTED_EDITED: { tone: 'success', icon: UserPenIcon },
  EDITED: { tone: 'warning', icon: PencilLineIcon },
};

export function SectionLookBadge({ look }: { look: SectionLook }) {
  const { t } = usePeopleTranslation();
  return (
    <Badge tone={LOOK[look].tone} icon={LOOK[look].icon}>
      {t(`prehire.review.look.${look}`)}
    </Badge>
  );
}

/** The fields of one section: the value publishing writes, what he sent when HR changed it, and the draft's value. */
export function SectionValues({ review, section }: { review: PrehireReview; section: PrehireSection }) {
  const { t } = usePeopleTranslation();
  const changed = new Set(review.sections.find((one) => one.section === section)?.changed_fields ?? []);
  return (
    <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
      {fieldsOf(review.space.fields, section).map(({ code }) => {
        const compare = compareWithDraft(review, code);
        const wide = (LIST_CODES as readonly string[]).includes(code) || code === 'national_address' || code === 'home_country_address';
        return (
          <div key={code} className={wide ? 'flex flex-col gap-1 sm:col-span-2' : 'flex flex-col gap-1'}>
            <dt className="text-xs font-medium text-muted-foreground">{t(`prehire.field.${code}`)}</dt>
            <dd className="flex flex-col gap-1 text-sm">
              <FieldValue code={code} data={review.reviewed} />
              {changed.has(code) ? (
                <div className="flex flex-col gap-1 text-xs">
                  <span className="font-medium text-warning-fg">{t('prehire.review.changedByHr')}</span>
                  <div className="text-muted-foreground">
                    {t('prehire.review.heSent')} <FieldValue code={code} data={review.submitted} />
                  </div>
                </div>
              ) : null}
              {compare === 'DIFFERENT' || compare === 'KEPT' ? (
                <div className="text-xs text-muted-foreground">
                  {t(compare === 'DIFFERENT' ? 'prehire.review.draftReplaced' : 'prehire.review.draftKept')} <FieldValue code={code} data={review.draft} />
                </div>
              ) : compare === 'SAME' ? (
                <span className="text-xs text-muted-foreground">{t('prehire.review.draftSame')}</span>
              ) : null}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

/**
 * HR's own values of one section (never shown to the new hire): the same controls he filled, checked like his,
 * saved with the section accepted. `refused` = the server's field problems after a save.
 */
export function SectionEditor({
  review,
  section,
  saving,
  refused,
  onSave,
  onCancel,
}: {
  review: PrehireReview;
  section: PrehireSection;
  saving: boolean;
  refused: SpaceErrors;
  onSave: (data: PrehireData) => void;
  onCancel: () => void;
}) {
  const { t } = usePeopleTranslation();
  const today = useTodayCivilDate();
  const fields = fieldsOf(review.space.fields, section);
  const codes = codesOf(review.space.fields, section);
  const [values, setValues] = useState<SpaceValues>(() => spaceValues(review.reviewed));
  const [errors, setErrors] = useState<SpaceErrors>({});
  const [cleared, setCleared] = useState<ReadonlySet<string>>(new Set());
  const shown: SpaceErrors = { ...Object.fromEntries(Object.entries(refused).filter(([path]) => !cleared.has(path))), ...errors };

  const form: SpaceForm = {
    values,
    errors: shown,
    disabled: saving,
    change: (next, paths) => {
      setValues(next);
      const touched = (path: string) => paths.includes(path) || paths.includes(codeOfPath(path));
      setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([path]) => !touched(path))));
      setCleared((previous) => new Set([...previous, ...Object.keys(refused).filter(touched)]));
    },
  };

  function submit(event: FormEvent) {
    event.preventDefault();
    const found = validateSpace(values, codes, today);
    setErrors(found);
    if (Object.keys(found).length > 0) return;
    onSave(toPrehireData(values, codes));
  }

  let parts: ReactNode;
  if (section === 'PERSONAL' || section === 'BANK') parts = <ValueFields form={form} fields={fields} />;
  else if (section === 'ADDRESS') parts = <AddressFields form={form} fields={fields} />;
  else parts = fields.map((field) => <ListPart key={field.code} form={form} code={field.code as ListCode} required={field.required} />);

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4" aria-label={t('prehire.review.editTitle', { section: t(`prehire.section.${section}`) })}>
      <p className="text-sm text-muted-foreground">{t('prehire.review.editHint')}</p>
      {Object.keys(shown).length > 0 ? (
        <InlineMessage tone="danger" role="alert">
          {t('form.error.summary')}
        </InlineMessage>
      ) : null}
      {parts}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={saving}>
          {saving ? t('common.saving') : t('prehire.review.saveEdit')}
        </Button>
        <Button type="button" variant="outline" disabled={saving} onClick={onCancel}>
          {t('common.cancel')}
        </Button>
      </div>
    </form>
  );
}
