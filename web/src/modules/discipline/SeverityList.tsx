import { ArrowDownIcon, ArrowUpIcon, CircleMinusIcon, PencilIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { Badge, FormDialog, Notice } from '@/modules/approvals/approvalsUi';
import { CATEGORY_NAME_MAX, type CategoryErrors, categoryRefusal, validateCategory } from './categories';
import { disciplineApi } from './disciplineApi';
import type { ViolationSeverityLevel } from './disciplineTypes';
import { SeverityBadge } from './disciplineUi';
import { type Severities, movedPlaces } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** Names a new severity, or gives one other names. The code is made by the server and never shown. */
function SeverityDialog({ severity, onClose, onSaved }: { severity: ViolationSeverityLevel | null; onClose: () => void; onSaved: (saved: ViolationSeverityLevel) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [values, setValues] = useState({ name_ar: severity?.name_ar ?? '', name_en: severity?.name_en ?? '' });
  const [errors, setErrors] = useState<CategoryErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    const { errors: found, body } = validateCategory(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => (severity ? disciplineApi.updateSeverity(client, severity.code, { ...body, active: severity.active }) : disciplineApi.createSeverity(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = categoryRefusal(outcome.failure);
    setErrors(refused);
    if (Object.keys(refused).length > 0) return true;
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t(severity ? 'severities.renameTitle' : 'severities.newTitle')}
      description={t(severity ? 'severities.renameHint' : 'severities.newHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('rule.save')}
    >
      {(['name_ar', 'name_en'] as const).map((key) => (
        <Field key={key} label={t(`categories.${key}`)} required error={errors[key] ? t(errors[key]) : undefined}>
          {(control) => (
            <Input
              {...control}
              name={`severity_${key}`}
              dir={key === 'name_ar' ? 'rtl' : 'ltr'}
              lang={key === 'name_ar' ? 'ar' : 'en'}
              maxLength={CATEGORY_NAME_MAX}
              value={values[key]}
              onChange={(event) => setValues((current) => ({ ...current, [key]: event.target.value }))}
            />
          )}
        </Field>
      ))}
    </FormDialog>
  );
}

/**
 * The severities of the company (T-0327), the least serious first: added, named again, put in another order, switched
 * off. None is deleted, because recorded violations hold them.
 */
export function SeverityList({ severities, mayManage }: { severities: Severities; mayManage: boolean }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [open, setOpen] = useState<ViolationSeverityLevel | 'new' | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const { items } = severities;

  /** Writes one after the other; with more than one the list is read again after it, also after a refusal: a part may be kept. */
  async function write(changes: Array<{ item: ViolationSeverityLevel; active?: boolean; position?: number }>, done: string) {
    setBusy(true);
    setFailure(null);
    setNotice(null);
    let refused: ApiFailure | null = null;
    for (const { item, active = item.active, position } of changes) {
      const outcome = await callApi(() => disciplineApi.updateSeverity(client, item.code, { name_ar: item.name_ar, name_en: item.name_en, active, ...(position === undefined ? {} : { position }) }));
      if (!outcome.ok) {
        refused = outcome.failure;
        break;
      }
      if (changes.length === 1) severities.put(outcome.data);
    }
    if (changes.length > 1) severities.reload();
    setBusy(false);
    setFailure(refused);
    if (!refused) setNotice(done);
  }

  if (severities.state.status === 'failed') return <ApiFailureState failure={severities.state.failure} onRetry={severities.reload} />;
  return (
    <>
      <Notice text={notice} />
      {failure ? (
        <div className="mb-4">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
      <p className="mb-4 text-sm text-muted-foreground">{t('severities.hint')}</p>
      {severities.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : items.length === 0 ? (
        <EmptyState icon={CircleMinusIcon} title={t('severities.empty')} />
      ) : (
        <ol aria-label={t('severities.title')} className="flex max-w-3xl flex-col divide-y divide-border rounded-card border border-border bg-card">
          {items.map((one, index) => {
            const name = severities.name(one.code);
            const move = (by: -1 | 1) => void write(movedPlaces(items, index, by), t('severities.moved', { name }));
            return (
              <li key={one.code} className="flex flex-wrap items-center gap-3 p-3 text-sm">
                <span className="flex min-w-40 flex-1 flex-wrap items-center gap-2">
                  <SeverityBadge severity={one.code} severities={severities} />
                  {one.active ? null : (
                    <Badge tone="muted" icon={CircleMinusIcon}>
                      {t('severities.off')}
                    </Badge>
                  )}
                </span>
                {mayManage ? (
                  <span className="flex flex-wrap items-center gap-2">
                    <Button type="button" size="icon" variant="outline" disabled={busy || index === 0} aria-label={t('severities.up', { name })} onClick={() => move(-1)}>
                      <ArrowUpIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" size="icon" variant="outline" disabled={busy || index === items.length - 1} aria-label={t('severities.down', { name })} onClick={() => move(1)}>
                      <ArrowDownIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" size="sm" variant="outline" disabled={busy} aria-label={`${t('categories.rename')} ${name}`} onClick={() => setOpen(one)}>
                      <PencilIcon aria-hidden="true" />
                      {t('categories.rename')}
                    </Button>
                    <Switch
                      checked={one.active}
                      disabled={busy}
                      aria-label={t('rule.switch', { name })}
                      onCheckedChange={(active) => void write([{ item: one, active }], t(active ? 'severities.switchedOn' : 'severities.switchedOff', { name }))}
                    />
                  </span>
                ) : null}
              </li>
            );
          })}
        </ol>
      )}
      {mayManage ? (
        <Button type="button" variant="outline" className="mt-4" disabled={busy} onClick={() => setOpen('new')}>
          <PlusIcon aria-hidden="true" />
          {t('severities.add')}
        </Button>
      ) : null}
      {open ? (
        <SeverityDialog
          severity={open === 'new' ? null : open}
          onClose={() => setOpen(null)}
          onSaved={(saved) => {
            severities.put(saved);
            setOpen(null);
            setFailure(null);
            setNotice(t('severities.saved'));
          }}
        />
      ) : null}
    </>
  );
}
