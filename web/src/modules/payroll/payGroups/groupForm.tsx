import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { isUnsure } from '../paySettings/items/itemChanges';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, cleanName, groupNameProblem, nameTaken } from './payGroupsModel';

/**
 * The names (and, for a new one, the legal entity) of a pay group with the server's rules on them: one form for the
 * dialog of the pay groups page and for the page that creates a group step by step (T-0278 S5).
 */
export function useGroupForm({
  group,
  entities,
  defaultEntity,
  known,
  onUnchanged,
  onSaved,
}: {
  /** The group to rename; without it a new one is made. */
  group?: PayGroup;
  entities: ReadonlyArray<{ id: string; name: string }>;
  defaultEntity: string;
  /** The groups there were when the form opened: one of the same name that is not among them is the one it made. null = not known. */
  known?: readonly PayGroup[] | null;
  /** Saved without a change: nothing was sent. */
  onUnchanged?: () => void;
  onSaved: (after: PayGroup) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [chosenEntity, setEntityId] = useState(defaultEntity);
  // The only one there is needs no choice, also when the list comes later than the form.
  const entityId = chosenEntity || (entities.length === 1 ? entities[0]!.id : '');
  const [nameAr, setNameAr] = useState(group?.name_ar ?? '');
  const [nameEn, setNameEn] = useState(group?.name_en ?? '');
  const [errors, setErrors] = useState<{ entity?: string; name_ar?: string; name_en?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The entity and name of a new group whose answer was lost. */
  const [doubt, setDoubt] = useState('');

  /** The group that was made though its answer never came. */
  async function findMade(name: string): Promise<PayGroup | null> {
    if (!known) return null;
    const now = await callApi(() => payGroupsApi.list(client, entityId));
    return (now.ok && now.data.items.find((one) => one.name_ar === name && one.legal_entity_id === entityId && !known.some(({ id }) => id === one.id))) || null;
  }

  async function submit() {
    const arProblem = groupNameProblem(nameAr, { required: true });
    const enProblem = groupNameProblem(nameEn, { required: false });
    const next: typeof errors = {};
    if (!entityId) next.entity = 'groups.err.entityRequired';
    if (arProblem) next.name_ar = `groups.err.${arProblem}`;
    if (enProblem) next.name_en = `groups.err.${enProblem}`;
    // The server keeps a name that is left out, and takes no empty one.
    else if (group?.name_en && !cleanName(nameEn)) next.name_en = 'groups.err.nameEnKept';
    setErrors(next);
    if (Object.keys(next).length > 0) return true;
    const names = { name_ar: cleanName(nameAr), ...(cleanName(nameEn) ? { name_en: cleanName(nameEn) } : {}) };
    if (group && names.name_ar === group.name_ar && (names.name_en ?? null) === (group.name_en ?? null)) {
      onUnchanged?.();
      return false;
    }
    setSaving(true);
    setFailure(null);
    const outcome = group
      ? await callApi(() => payGroupsApi.update(client, group.id, names))
      : await callApi(() => payGroupsApi.create(client, { legal_entity_id: entityId, ...names }));
    if (outcome.ok) {
      setSaving(false);
      onSaved(outcome.data);
      return false;
    }
    const key = `${entityId}|${names.name_ar}`;
    const lost = !group && isUnsure(outcome.failure);
    if (lost) setDoubt(key);
    const made = lost || (doubt === key && nameTaken(outcome.failure)) ? await findMade(names.name_ar) : null;
    setSaving(false);
    if (made) {
      onSaved(made);
      return false;
    }
    if (nameTaken(outcome.failure)) {
      setErrors({ name_ar: 'groups.err.nameTaken' });
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const fields = (
    <>
      {group ? null : (
        <Field label={t('groups.form.entity')} required error={errors.entity ? t(errors.entity) : undefined}>
          {(control) => (
            <Select
              {...control}
              value={entityId}
              onChange={(event) => {
                setEntityId(event.target.value);
                // A name taken in one legal entity may be free in another.
                setErrors({});
              }}
            >
              <option value="">{t('groups.form.pickEntity')}</option>
              {entities.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('groups.form.nameAr')} required error={errors.name_ar ? t(errors.name_ar) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={nameAr}
            onChange={(event) => {
              setNameAr(event.target.value);
              setErrors((before) => ({ ...before, name_ar: undefined }));
            }}
          />
        )}
      </Field>
      <Field label={t('groups.form.nameEn')} hint={t('groups.form.nameEnHint')} error={errors.name_en ? t(errors.name_en) : undefined}>
        {(control) => (
          <Input
            {...control}
            dir="ltr"
            lang="en"
            value={nameEn}
            onChange={(event) => {
              setNameEn(event.target.value);
              setErrors((before) => ({ ...before, name_en: undefined }));
            }}
          />
        )}
      </Field>
    </>
  );
  return { fields, submit, saving, failure, hasErrors: Object.values(errors).some(Boolean) };
}
