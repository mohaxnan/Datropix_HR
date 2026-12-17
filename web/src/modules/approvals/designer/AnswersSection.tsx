import { Link } from '@/app/router';
import { Attachments } from '@/components/attachments';
import { useDateFormatters } from '@/lib/date';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { shortRef } from '../approvalsForms';
import type { FormField } from '../approvalsTypes';
import { NotSet, usePersonLabel, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { REQUEST_OWNER_TYPE } from './FileAnswer';
import { type FormValues, fileIds, formatUnits } from './formModel';

/** One answer as people read it: option labels, «1,250.00 ر.س», Hijri · Gregorian dates, yes / no, a name. */
function useAnswerText() {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  return (field: FormField, value: unknown): string | null => {
    if (value === null || value === undefined || value === '') return null;
    const option = (code: unknown) => {
      const found = field.options?.find((candidate) => candidate.code === code);
      return found ? pick(found.label_ar, found.label_en) : String(code);
    };
    switch (field.field_type) {
      case 'AMOUNT':
        return typeof value === 'number' ? t('rd.answer.amount_value', { amount: formatUnits(value, 2, true) }) : String(value);
      case 'NUMBER':
        return typeof value === 'number' ? formatUnits(value, field.decimals ?? 0, true) : String(value);
      case 'DATE':
        return typeof value === 'string' ? dates.civil(value) : String(value);
      case 'DATE_RANGE': {
        const range = value as { from?: string; to?: string };
        return range.from && range.to ? t('rd.answer.range_value', { from: dates.civil(range.from), to: dates.civil(range.to) }) : null;
      }
      case 'SINGLE_CHOICE':
        return option(value);
      case 'MULTI_CHOICE':
        return Array.isArray(value) ? value.map(option).join('، ') : option(value);
      case 'YES_NO':
        return value === true ? t('rd.answer.yes') : value === false ? t('rd.answer.no') : String(value);
      default:
        return typeof value === 'string' ? value : JSON.stringify(value);
    }
  };
}

/** label → answer, in the form's order (EMPLOYEE answers as a name link to the profile, files with their state). */
export function AnswersList({
  fields,
  answers,
  requestId,
  values,
}: {
  fields: readonly FormField[];
  answers: Record<string, unknown>;
  /** The sent request: its files can be opened. */
  requestId?: string;
  /** Before sending: the form, which knows the names of the files. */
  values?: FormValues;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const text = useAnswerText();
  const hasEmployee = fields.some((field) => field.field_type === 'EMPLOYEE' && field.key && answers[field.key]);
  const rows = fields.filter((field) => field.key && field.key in answers);
  return (
    <dl className="grid grid-cols-1 gap-x-8 gap-y-3 sm:grid-cols-2">
      {rows.map((field) => {
        const value = answers[field.key!];
        if (field.field_type === 'ATTACHMENT' && requestId) {
          const label = pick(field.label_ar, field.label_en);
          return (
            <div key={field.key} className="sm:col-span-2">
              <dt className="sr-only">{label}</dt>
              <dd>
                <Attachments ownerType={REQUEST_OWNER_TYPE} ownerId={requestId} title={label} readOnly mayCheckAgain only={fileIds(value)} />
              </dd>
            </div>
          );
        }
        if (field.field_type === 'ATTACHMENT') {
          const held = values?.[field.key!];
          const files = held && typeof held === 'object' && 'owner' in held ? held.files.filter((file) => fileIds(value).includes(file.id ?? '')) : [];
          return (
            <div key={field.key} className="flex flex-col gap-1">
              <dt className="text-xs font-medium text-muted-foreground">{pick(field.label_ar, field.label_en)}</dt>
              <dd className="text-sm">
                {files.length > 0 ? (
                  <ul className="flex flex-col gap-1">
                    {files.map((file) => (
                      <li key={file.id} className="wrap-anywhere">
                        <bdi>{file.name}</bdi>
                        {file.state === 'checking' ? <span className="text-muted-foreground"> ({t('rd.answer.files_checking')})</span> : null}
                      </li>
                    ))}
                  </ul>
                ) : (
                  t('rd.answer.files_count', { n: fileIds(value).length })
                )}
              </dd>
            </div>
          );
        }
        return (
          <div key={field.key} className={field.field_type === 'LONG_TEXT' ? 'flex flex-col gap-1 sm:col-span-2' : 'flex flex-col gap-1'}>
            <dt className="text-xs font-medium text-muted-foreground">{pick(field.label_ar, field.label_en)}</dt>
            <dd className="text-sm whitespace-pre-line">
              {field.field_type === 'EMPLOYEE' && hasEmployee && typeof value === 'string' ? <EmployeeName id={value} /> : (text(field, value) ?? <NotSet />)}
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

function EmployeeName({ id }: { id: string }) {
  const person = usePersonLabel();
  const directory = useVisibleEmployees();
  const found = directory.state.status === 'ready' ? directory.state.data.items.find((employee) => employee.id === id) : undefined;
  return (
    <Link href={`/people/employees/${encodeURIComponent(id)}`} className="text-primary underline-offset-4 hover:underline">
      {found ? person(found) : shortRef(id)}
    </Link>
  );
}

/**
 * «بيانات الطلب» on the request detail (spec 10 §7): the answers in the viewer's language with the form
 * version. Nothing when the type has no form or the viewer may not see the answers (`answers` null).
 */
export function AnswersSection({
  fields,
  answers,
  version,
  requestId,
}: {
  fields: readonly FormField[];
  answers: Record<string, unknown> | null | undefined;
  version: number | null | undefined;
  requestId: string;
}) {
  const { t } = useApprovalsTranslation();
  if (!answers || fields.length === 0) return null;
  return (
    <section aria-labelledby="rd-answers" className="mb-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <div className="mb-4 flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="rd-answers" className="text-base font-semibold">
          {t('rd.detail.answers')}
        </h2>
        {version ? <span className="text-xs text-muted-foreground">{t('rd.form.version', { n: version })}</span> : null}
      </div>
      <AnswersList fields={fields} answers={answers} requestId={requestId} />
    </section>
  );
}
