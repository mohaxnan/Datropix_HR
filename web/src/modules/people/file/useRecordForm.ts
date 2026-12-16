import { useState } from 'react';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type Errors, serverErrors } from './fileForms';

export type RecordForm<V extends object> = ReturnType<typeof useRecordForm<V, unknown>>;

/** The state of one short add/edit form of the file; `form` goes into `FormDialog`. */
export function useRecordForm<V extends object, R>({
  initial,
  validate,
  send,
  refusals = serverErrors,
  onSaved,
}: {
  initial: () => V;
  validate: (values: V) => Errors<V>;
  send: (values: V) => Promise<ClientResult<R>>;
  /** Server `details` → field errors, where the fields are not named like the values. */
  refusals?: (details: ApiFailure['details'], values: V) => Errors<V>;
  onSaved: (saved: R) => void;
}) {
  const { t } = usePeopleTranslation();
  const [values, setValues] = useState<V>(initial);
  const [errors, setErrors] = useState<Errors<V>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  function set<K extends keyof V & string>(field: K, value: V[K]) {
    setValues((previous) => ({ ...previous, [field]: value }));
    setErrors((previous) => ({ ...previous, [field]: undefined }));
  }

  async function onSubmit(): Promise<boolean> {
    setFailure(null);
    const found = validate(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => send(values));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = refusals(outcome.failure.details, values);
    setErrors(refused);
    setFailure(outcome.failure);
    return Object.keys(refused).length > 0;
  }

  return {
    values,
    set,
    setValues,
    error: (field: keyof V & string): string | undefined => {
      const key: string | undefined = errors[field];
      return key ? t(key) : undefined;
    },
    form: { saving, failure, hasErrors: Object.values(errors).some(Boolean), onSubmit },
  };
}
