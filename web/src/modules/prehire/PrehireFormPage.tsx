import { ArrowDownIcon, ArrowUpIcon, ClipboardListIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { type PrehireForm, prehireApi } from './prehireApi';
import {
  type FormErrors,
  type FormRow,
  MAX_PAPERS,
  PREHIRE_SECTIONS,
  type PaperRow,
  formRows,
  formServerErrors,
  hasFormErrors,
  newPaper,
  paperRows,
  toFormInput,
  validateForm,
} from './prehireModel';

/**
 * `/people/prehire-form` (T-0264 S1): what a new hire fills himself — which fields of the catalogue are asked and
 * which of them are required, and the papers to upload. Opened from the settings hub next to the employee fields.
 * Needs `people.employee.write` over the whole company; others get the denied state.
 */
export function PrehireFormPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => prehireApi.form(client), [client]);
  const [saved, setSaved] = useState(false);
  return (
    <>
      <PageHeader title={t('prehire.form.title')} subtitle={t('prehire.form.subtitle')} />
      <div role="status" aria-live="polite">
        {saved ? (
          <InlineMessage tone="success" className="mb-4">
            {t('prehire.form.saved')}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <DeniedState description={t('prehire.form.denied')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )
      ) : (
        <FormEditor
          key={JSON.stringify(state.data)}
          form={state.data}
          onChange={() => setSaved(false)}
          onSaved={(form) => {
            setData(form);
            setSaved(true);
          }}
        />
      )}
    </>
  );
}

function FormEditor({ form, onChange, onSaved }: { form: PrehireForm; onChange: () => void; onSaved: (form: PrehireForm) => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick, other } = useBilingual();
  const { can } = usePermissions();
  const mayWrite = can(PERMISSION.employeeWrite);
  const [rows, setRows] = useState<FormRow[]>(() => formRows(form));
  const [papers, setPapers] = useState<PaperRow[]>(() => paperRows(form));
  const [errors, setErrors] = useState<FormErrors>({ papers: {} });
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  function changeRow(code: string, change: Partial<FormRow>) {
    onChange();
    setRows((previous) =>
      previous.map((row) => {
        if (row.code !== code) return row;
        const next = { ...row, ...change };
        // A field that is not asked cannot be required; one made required is asked.
        if (change.asked === false) next.required = false;
        if (change.required === true) next.asked = true;
        return next;
      }),
    );
    setErrors((previous) => ({ ...previous, fields: undefined }));
  }

  function changePaper(key: string, change: Partial<PaperRow>) {
    onChange();
    setPapers((previous) => previous.map((paper) => (paper.key === key ? { ...paper, ...change } : paper)));
    setErrors((previous) => ({ ...previous, papers: { ...previous.papers, [key]: {} } }));
  }

  function move(index: number, by: -1 | 1) {
    onChange();
    setPapers((previous) => {
      const next = [...previous];
      const [paper] = next.splice(index, 1);
      next.splice(index + by, 0, paper!);
      return next;
    });
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    onChange();
    const found = validateForm(rows, papers);
    setErrors(found);
    if (hasFormErrors(found)) return;
    setSaving(true);
    const outcome = await callApi(() => prehireApi.saveForm(client, toFormInput(rows, papers)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return;
    }
    const refused = formServerErrors(outcome.failure.details, papers);
    setErrors(refused);
    setFailure(hasFormErrors(refused) ? null : outcome.failure);
  }

  const hasPaperErrors = Object.values(errors.papers).some((one) => Object.keys(one).length > 0);
  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex max-w-4xl flex-col gap-6">
      {/* Compared as they are sent: each reading of the papers gives its rows new keys. */}
      <LeaveUnsaved when={JSON.stringify(toFormInput(rows, papers)) !== JSON.stringify(toFormInput(formRows(form), paperRows(form)))} />
      {form.built_in ? <InlineMessage tone="info">{t('prehire.form.builtIn')}</InlineMessage> : null}
      <p className="text-sm text-muted-foreground">{t('prehire.form.kept')}</p>
      {errors.fields || errors.count || hasPaperErrors ? (
        <InlineMessage tone="danger" role="alert">
          {errors.fields ? t(errors.fields) : errors.count ? t(errors.count) : t('form.error.summary')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}

      <section aria-labelledby="prehire-form-fields" className="flex flex-col gap-4">
        <div>
          <h2 id="prehire-form-fields" className="text-lg font-semibold">
            {t('prehire.form.fieldsTitle')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('prehire.form.fieldsHint')}</p>
        </div>
        {PREHIRE_SECTIONS.filter((section) => section !== 'PAPERS').map((section) => (
          <fieldset key={section} className="rounded-card border border-border p-4">
            <legend className="px-1 text-base font-semibold">{t(`prehire.section.${section}`)}</legend>
            <ul className="flex flex-col divide-y divide-border">
              {rows
                .filter((row) => row.section === section)
                .map((row) => (
                  <li key={row.code} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 py-2">
                    <span className="text-sm font-medium">{t(`prehire.field.${row.code}`)}</span>
                    <span className="flex flex-wrap gap-4">
                      <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          name={`asked.${row.code}`}
                          disabled={!mayWrite}
                          checked={row.asked}
                          onChange={(event) => changeRow(row.code, { asked: event.target.checked })}
                          className="size-4 accent-primary"
                        />
                        {t('prehire.form.asked')}
                        <span className="sr-only">: {t(`prehire.field.${row.code}`)}</span>
                      </label>
                      <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          name={`required.${row.code}`}
                          disabled={!mayWrite}
                          checked={row.required}
                          onChange={(event) => changeRow(row.code, { required: event.target.checked })}
                          className="size-4 accent-primary"
                        />
                        {t('prehire.form.required')}
                        <span className="sr-only">: {t(`prehire.field.${row.code}`)}</span>
                      </label>
                    </span>
                  </li>
                ))}
            </ul>
          </fieldset>
        ))}
      </section>

      <section aria-labelledby="prehire-form-papers" className="flex flex-col gap-4">
        <div>
          <h2 id="prehire-form-papers" className="text-lg font-semibold">
            {t('prehire.form.papersTitle')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('prehire.form.papersHint', { max: MAX_PAPERS })}</p>
        </div>
        {papers.length === 0 ? (
          <EmptyState icon={ClipboardListIcon} title={t('prehire.form.noPapersTitle')} description={t('prehire.form.noPapers')} />
        ) : (
          <ol aria-label={t('prehire.form.papersTitle')} className="flex flex-col gap-3">
            {papers.map((paper, index) => {
              const problem = errors.papers[paper.key] ?? {};
              const name = pick(paper.name_ar, paper.name_en).trim() || other(paper.name_ar, paper.name_en).trim() || t('prehire.form.paperN', { n: index + 1 });
              return (
                <li key={paper.key} className="flex flex-col gap-3 rounded-card border border-border p-4">
                  <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <Field label={t('prehire.form.paperNameAr')} required error={problem.name_ar ? t(problem.name_ar) : undefined}>
                      {(control) => (
                        <Input
                          {...control}
                          name={`papers.${index}.name_ar`}
                          disabled={!mayWrite}
                          value={paper.name_ar}
                          maxLength={200}
                          onChange={(event) => changePaper(paper.key, { name_ar: event.target.value })}
                        />
                      )}
                    </Field>
                    <Field label={t('prehire.form.paperNameEn')} required error={problem.name_en ? t(problem.name_en) : undefined}>
                      {(control) => (
                        <Input
                          {...control}
                          name={`papers.${index}.name_en`}
                          dir="ltr"
                          disabled={!mayWrite}
                          value={paper.name_en}
                          maxLength={200}
                          onChange={(event) => changePaper(paper.key, { name_en: event.target.value })}
                        />
                      )}
                    </Field>
                  </div>
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
                      <input
                        type="checkbox"
                        name={`papers.${index}.required`}
                        disabled={!mayWrite}
                        checked={paper.required}
                        onChange={(event) => changePaper(paper.key, { required: event.target.checked })}
                        className="size-4 accent-primary"
                      />
                      {t('prehire.form.paperRequired')}
                    </label>
                    {mayWrite ? (
                      <span className="flex flex-wrap gap-1">
                        <Button type="button" size="sm" variant="ghost" disabled={index === 0} onClick={() => move(index, -1)}>
                          <ArrowUpIcon aria-hidden="true" />
                          <span className="sr-only">{t('prehire.form.up', { name })}</span>
                        </Button>
                        <Button type="button" size="sm" variant="ghost" disabled={index === papers.length - 1} onClick={() => move(index, 1)}>
                          <ArrowDownIcon aria-hidden="true" />
                          <span className="sr-only">{t('prehire.form.down', { name })}</span>
                        </Button>
                        <Button type="button" size="sm" variant="ghost" onClick={() => {
                            onChange();
                            setPapers((previous) => previous.filter((one) => one.key !== paper.key));
                          }}
                        >
                          <Trash2Icon aria-hidden="true" />
                          {t('prehire.form.removePaper')}
                          <span className="sr-only">: {name}</span>
                        </Button>
                      </span>
                    ) : null}
                  </div>
                </li>
              );
            })}
          </ol>
        )}
        {mayWrite ? (
          <div>
            <Button
              type="button"
              variant="outline"
              disabled={papers.length >= MAX_PAPERS}
              onClick={() => {
                onChange();
                setPapers((previous) => [...previous, newPaper()]);
              }}
            >
              <PlusIcon aria-hidden="true" />
              {t('prehire.form.addPaper')}
            </Button>
          </div>
        ) : null}
      </section>

      {mayWrite ? (
        <div className="flex flex-wrap items-center gap-3">
          <Button type="submit" disabled={saving}>
            {saving ? t('common.saving') : t('prehire.form.save')}
          </Button>
        </div>
      ) : null}
    </form>
  );
}
