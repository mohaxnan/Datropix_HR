import { type ReactNode, useEffect, useState } from 'react';
import { Attachments, UNSENT_OWNER_TYPE, type UnsentFiles, unsentIds, unsentProblem } from '@/components/attachments';
import { Field, type FieldControlProps, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useCategories } from './categories';
import { disciplineApi } from './disciplineApi';
import type { ViolationSeverity, ViolationType } from './disciplineTypes';
import { useTypeName } from './disciplineUi';
import { useSeverities } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

// What recording a violation (HR) and reporting one (a manager) ask in the same way (T-0299).

/** The most files that can go with a violation (contract `attachment_file_ids`). */
export const FILES_MAX = 10;

const NO_TYPES: ClientResult<{ items: ViolationType[] }> = { data: { items: [] }, response: new Response() };

/** The active rules that apply to this employee; nothing is asked before he is chosen. */
export function useTypesFor(employeeId: string) {
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => (employeeId ? disciplineApi.listTypesFor(client, employeeId) : Promise.resolve(NO_TYPES)), [client, employeeId]);
  return { state, reload, items: state.status === 'ready' ? state.data.items.filter((type) => type.active) : [] };
}

/** The rules in a list, under their categories. */
export function TypeSelect({
  control,
  employeeId,
  types,
  value,
  onChange,
}: {
  control: FieldControlProps;
  employeeId: string;
  types: ReturnType<typeof useTypesFor>;
  value: string;
  onChange: (code: string) => void;
}) {
  const { t } = useDisciplineTranslation();
  const typeName = useTypeName();
  const { name: categoryName } = useCategories();
  const categories = [...new Set(types.items.map((type) => type.category))];
  const first = !employeeId ? t('record.pickEmployeeFirst') : types.state.status === 'loading' ? t('common.loading') : t('record.pickType');
  return (
    <Select {...control} name="violation_code" disabled={!employeeId} value={value} onChange={(event) => onChange(event.target.value)}>
      <option value="">{first}</option>
      {categories.map((category) => (
        <optgroup key={category} label={categoryName(category)}>
          {types.items
            .filter((type) => type.category === category)
            .map((type) => (
              <option key={type.code} value={type.code}>
                {typeName(type)}
              </option>
            ))}
        </optgroup>
      ))}
    </Select>
  );
}

/** A chosen rule that does not apply to the employee chosen after it is taken back. */
export function useDropForeignType(types: ReturnType<typeof useTypesFor>, code: string, drop: () => void) {
  const gone = types.state.status === 'ready' && code !== '' && !types.items.some((type) => type.code === code);
  useEffect(() => {
    if (gone) drop();
  });
}

export function TimeField({ value, error, onChange }: { value: string; error?: ReactNode; onChange: (value: string) => void }) {
  const { t } = useDisciplineTranslation();
  return (
    <Field label={t('record.time')} hint={t('record.timeHint')} error={error}>
      {(control) => <Input {...control} type="time" name="occurred_time" dir="ltr" value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

/** '' = the severity of the rule, which holds also when it was switched off. */
export function SeverityField({ value, rule, error, onChange }: { value: ViolationSeverity | ''; rule: ViolationType | undefined; error?: string; onChange: (value: ViolationSeverity | '') => void }) {
  const { t } = useDisciplineTranslation();
  const severities = useSeverities();
  return (
    <Field label={t('record.severity')} hint={severities.state.status === 'failed' ? t('severities.failed') : undefined} error={error}>
      {(control) => (
        <Select {...control} name="severity" value={value} onChange={(event) => onChange(event.target.value)}>
          <option value="">{rule?.severity ? t('record.severityByRule', { severity: severities.name(rule.severity) }) : t('record.severityNone')}</option>
          {severities.offered(value).map(({ code }) => (
            <option key={code} value={code}>
              {severities.name(code)}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

/** Whether the rule asks for words: only when it is chosen (T-0327). */
export const asksReason = (rule: ViolationType | undefined): boolean => rule?.reason_required === true;

/** Why the files cannot go now: the key of its message; null = they can. */
export function filesError(held: UnsentFiles, required: boolean): string | null {
  const problem = unsentProblem(held.files);
  if (problem) return { uploading: 'record.error.filesUploading', not_uploaded: 'record.error.filesNotUploaded', unusable: 'record.error.filesUnusable' }[problem];
  return required && unsentIds(held.files).length === 0 ? 'record.error.files' : null;
}

/** Names the files in the answer of the server: the key of its message, or null. */
export function filesRefusal(failure: ApiFailure): string | null {
  const detail = failure.details.find(({ field }) => field.startsWith('attachment_file_ids'));
  if (!detail) return null;
  if (detail.code === 'REQUIRED') return 'record.error.files';
  return detail.code === 'NOT_UPLOADED' ? 'record.error.filesNotUploaded' : 'record.error.filesUnusable';
}

export function FilesField({
  held,
  required,
  error,
  onChange,
}: {
  held: UnsentFiles;
  required: boolean;
  error?: string;
  onChange: (files: UnsentFiles['files']) => void;
}) {
  const { t } = useDisciplineTranslation();
  return (
    <Attachments
      ownerType={UNSENT_OWNER_TYPE}
      ownerId={held.owner}
      title={t('record.files')}
      required={required}
      help={t(required ? 'record.filesRequired' : 'record.filesOptional', { max: FILES_MAX })}
      error={error}
      max={FILES_MAX}
      onFilesChange={(files) => {
        if (JSON.stringify(files) !== JSON.stringify(held.files)) onChange(files);
      }}
    />
  );
}

/** The files of a form that is still being written, with their error. */
export function useHeldFiles(start: () => UnsentFiles) {
  const [held, setHeld] = useState<UnsentFiles>(start);
  const [error, setError] = useState<string | null>(null);
  return {
    held,
    error,
    setError,
    ids: unsentIds(held.files),
    change: (files: UnsentFiles['files']) => {
      setHeld((before) => ({ ...before, files }));
      setError(null);
    },
  };
}
