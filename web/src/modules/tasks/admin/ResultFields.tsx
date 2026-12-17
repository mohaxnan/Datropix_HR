import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { FIELD_TYPES, type FieldType, type FormField } from '@/modules/approvals/approvalsTypes';
import { usePick } from '@/modules/approvals/approvalsUi';
import { FieldEditor } from '@/modules/approvals/designer/FieldEditor';
import { useApprovalsTranslation } from '@/modules/approvals/useApprovalsTranslation';
import { useTasksTranslation } from '../useTasksTranslation';
import { RESULT_FIELDS_MAX, withKeys } from './ruleModel';

/** An employee and a file as an answer wait for the server (T-0199 slice 5). */
const TYPES = FIELD_TYPES.filter((type) => type !== 'EMPLOYEE' && type !== 'ATTACHMENT');

/** What the assignee writes when he closes the task: the same fields and the same editor as a request form. */
export function ResultFields({
  fields,
  usedIn,
  error,
  onChange,
}: {
  fields: readonly FormField[];
  /** Names of the steps whose condition asks about this field. */
  usedIn: (key: string) => string[];
  error?: string;
  onChange: (fields: FormField[]) => void;
}) {
  const { t } = useTasksTranslation();
  const { t: ta } = useApprovalsTranslation();
  const pick = usePick();
  const [editing, setEditing] = useState<{ index: number | null; type: FieldType } | null>(null);
  const current = editing && editing.index !== null ? fields[editing.index]! : null;
  return (
    <div className="flex flex-col gap-2">
      {fields.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {fields.map((field, index) => {
            const name = pick(field.label_ar, field.label_en);
            return (
              <li key={field.key} className="flex items-center justify-between gap-2 rounded-input border border-border px-3 py-1">
                <span className="min-w-0 text-sm">
                  <span className="font-medium break-words">{name}</span>
                  <span className="text-muted-foreground">
                    {' · '}
                    {ta(`rd.field.type.${field.field_type}`)}
                    {' · '}
                    {t(field.required ? 'rule.asks.required' : 'rule.asks.optional')}
                  </span>
                </span>
                <span className="flex shrink-0">
                  <Button type="button" size="icon" variant="ghost" aria-label={t('rule.edit_named', { name })} onClick={() => setEditing({ index, type: field.field_type })}>
                    <PencilIcon aria-hidden="true" />
                  </Button>
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    aria-label={t('rule.asks.remove', { name })}
                    onClick={() => onChange(fields.filter((_, at) => at !== index).map((other) => (other.show_if?.field_key === field.key ? { ...other, show_if: null } : other)))}
                  >
                    <Trash2Icon aria-hidden="true" />
                  </Button>
                </span>
              </li>
            );
          })}
        </ul>
      ) : null}
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
      {fields.length < RESULT_FIELDS_MAX ? (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button type="button" size="sm" variant="outline" className="self-start">
              <PlusIcon aria-hidden="true" />
              {t('rule.asks.add')}
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            {TYPES.map((type) => (
              <DropdownMenuItem key={type} onSelect={() => setEditing({ index: null, type })}>
                {ta(`rd.field.type.${type}`)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}
      {editing ? (
        // React carries the editor's submit on to the rule's form around it, which would save the rule.
        <div onSubmit={(event) => event.stopPropagation()}>
          <FieldEditor
            field={current}
            fieldType={editing.type}
            earlier={fields.slice(0, editing.index ?? fields.length)}
            usedIn={current?.key ? usedIn(current.key) : []}
            onClose={() => setEditing(null)}
            onSave={(field) => {
              const { index } = editing;
              onChange(withKeys(index === null ? [...fields, field] : fields.map((other, at) => (at === index ? field : other))));
              setEditing(null);
            }}
          />
        </div>
      ) : null}
    </div>
  );
}
