import { ArrowDownIcon, ArrowUpIcon, EllipsisVerticalIcon, EyeIcon, GripVerticalIcon, PlusIcon, RouteIcon, Trash2Icon } from 'lucide-react';
import { type DragEvent, useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { moveItem } from '../approvalsForms';
import { approvalsApi } from '../approvalsApi';
import { FIELD_TYPES, type FieldType, type FormField } from '../approvalsTypes';
import { Badge, FormDialog, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { useNarrow } from './designerUi';
import { FieldEditor } from './FieldEditor';
import { CONDITION_TYPES, MAX_FIELDS, chainsUsingField, copyField, fieldErrorPath, previewFields } from './formModel';
import { FormPreview, PreviewDialog } from './PreviewDialog';
import type { DesignerContext } from './RequestTypeDesigner';

type Editing = { index: number | null; type: FieldType } | null;

/**
 * Tab «النموذج» (spec 10 §3.2): the fields in order with a live preview beside them (a full-screen sheet on
 * a phone). Reorder by drag OR the row menu «نقل لأعلى / لأسفل» (keyboard, WCAG 2.5.7). Edits stay local
 * until «حفظ المسودة»; publishing makes them a new version. Company types only: a built-in one takes no fields.
 */
export function FormTab({ context }: { context: DesignerContext }) {
  return context.type.takes_fields ? <CompanyForm context={context} /> : <ModuleForm context={context} />;
}

/** A built-in type: its module asks what it needs. Fields a company stored here before are shown, not used. */
function ModuleForm({ context: { type, unusedFields } }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <InlineMessage tone="info">
        {type.module ? t('rd.field.from_module', { module: t(`rd.module.${type.module}`, { defaultValue: type.module }) }) : t('rd.field.from_system')}
      </InlineMessage>
      {unusedFields.length > 0 ? (
        <section aria-labelledby="rd-unused-heading" className="flex flex-col gap-3">
          <h2 id="rd-unused-heading" className="text-base font-semibold">
            {t('rd.field.unused')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('rd.field.unused_hint')}</p>
          <ul className="flex flex-col gap-2">
            {unusedFields.map((field) => (
              <li key={field.key} className="flex flex-wrap items-center justify-between gap-2 rounded-input border border-border bg-card p-3">
                <span className="min-w-0 text-sm font-medium">{pick(field.label_ar, field.label_en)}</span>
                <span className="text-xs text-muted-foreground">{t(`rd.field.type.${field.field_type}`)}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}

function CompanyForm({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const narrow = useNarrow();
  const { type, form, chains, setForm, setDirty, reloadType, notify } = context;
  const savedFields = form?.fields ?? [];
  const [fields, setFields] = useState<FormField[]>(() => [...savedFields]);
  const [editing, setEditing] = useState<Editing>(null);
  const [blocked, setBlocked] = useState<{ name: string; paths: string[] } | null>(null);
  const [removing, setRemoving] = useState<number | null>(null);
  const [rowErrors, setRowErrors] = useState<Record<number, string>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);
  const isDirty = JSON.stringify(fields) !== JSON.stringify(savedFields);

  useEffect(() => setDirty('form', isDirty), [isDirty, setDirty]);

  const typeLabel = (fieldType: FieldType) => t(`rd.field.type.${fieldType}`);

  function move(index: number, delta: -1 | 1) {
    const to = index + delta;
    if (to < 0 || to >= fields.length) return;
    const field = fields[index]!;
    // A field can't move above the field it depends on.
    const dependsOnAbove = delta === -1 && field.show_if && fields[to]!.key === field.show_if.field_key;
    const triggerBelow = delta === 1 && fields[to]!.show_if && fields[to]!.show_if!.field_key === field.key;
    if (dependsOnAbove || triggerBelow) {
      setAnnouncement(t('rd.field.move_blocked'));
      return;
    }
    setFields(moveItem(fields, index, delta));
    setAnnouncement(t('rd.field.moved', { name: pick(field.label_ar, field.label_en), n: to + 1 }));
  }

  function moveTo(from: number, to: number) {
    if (from === to) return;
    let next = [...fields];
    const [item] = next.splice(from, 1);
    next.splice(to, 0, item!);
    // Never put a field above its trigger: if so, keep the old order.
    const broken = next.some((field, i) => field.show_if && next.findIndex((c) => c.key === field.show_if!.field_key) > i);
    if (broken) {
      setAnnouncement(t('rd.field.move_blocked'));
      next = fields;
    } else {
      setAnnouncement(t('rd.field.moved', { name: pick(item!.label_ar, item!.label_en), n: to + 1 }));
    }
    setFields(next);
  }

  function askRemove(index: number) {
    const field = fields[index]!;
    const paths = field.key ? chainsUsingField(chains, field.key) : [];
    if (paths.length > 0) {
      setBlocked({ name: pick(field.label_ar, field.label_en), paths });
      return;
    }
    setRemoving(index);
  }

  function remove(index: number) {
    const key = fields[index]!.key;
    // Fields that depended on it are shown always from now on.
    setFields(
      fields
        .filter((_, i) => i !== index)
        .map((field) => (key && field.show_if?.field_key === key ? { ...field, show_if: null } : field)),
    );
    setRemoving(null);
    setAnnouncement(t('rd.field.removed'));
  }

  async function save() {
    setFailure(null);
    setRowErrors({});
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.saveForm(client, type.id, { fields }));
    setSaving(false);
    if (outcome.ok) {
      setForm(outcome.data);
      setFields([...outcome.data.fields]);
      notify(t('rd.form.saved'));
      reloadType();
      return;
    }
    const errors: Record<number, string> = {};
    for (const detail of outcome.failure.details) {
      const at = fieldErrorPath(detail.field);
      if (at) errors[at.index] = t('rd.form.row_error');
    }
    // 409 = a removed field is still used by a path condition (the failure text says so).
    setFailure(outcome.failure);
    setRowErrors(errors);
  }

  function onDrop(event: DragEvent, to: number) {
    event.preventDefault();
    if (dragFrom !== null) moveTo(dragFrom, to);
    setDragFrom(null);
  }

  const list = (
    <section aria-labelledby="rd-fields-heading" className="flex min-w-0 flex-col gap-3">
      <h2 id="rd-fields-heading" className="text-base font-semibold">
        {t('rd.field.title')}
      </h2>
      <div role="status" aria-live="polite" className="sr-only">
        {announcement}
      </div>
      {fields.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.field.empty')}</p> : null}
      <ol className="flex flex-col gap-2">
        {fields.map((field, index) => {
          const name = pick(field.label_ar, field.label_en);
          return (
            <li
              key={field.key ?? `new-${index}`}
              draggable
              onDragStart={(event) => {
                setDragFrom(index);
                event.dataTransfer.effectAllowed = 'move';
              }}
              onDragOver={(event) => event.preventDefault()}
              onDrop={(event) => onDrop(event, index)}
              onDragEnd={() => setDragFrom(null)}
              className={cn(
                'flex items-center gap-2 rounded-input border bg-card p-2',
                rowErrors[index] ? 'border-danger-border' : 'border-border',
                dragFrom === index && 'opacity-60',
              )}
            >
              <GripVerticalIcon className="size-4 shrink-0 cursor-grab text-muted-foreground" aria-hidden="true" />
              <span className="w-6 shrink-0 text-center text-sm tabular-nums text-muted-foreground">{index + 1}</span>
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <button
                  type="button"
                  className="truncate text-start text-sm font-medium text-primary underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                  onClick={() => setEditing({ index, type: field.field_type })}
                >
                  {name}
                  {field.required ? (
                    <>
                      <span aria-hidden="true" className="text-danger-fg">
                        {' '}*
                      </span>
                      <span className="sr-only"> {t('rd.field.required')}</span>
                    </>
                  ) : null}
                </button>
                <span className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
                  {typeLabel(field.field_type)}
                  {field.key ? null : <Badge tone="info" icon={PlusIcon}>{t('rd.field.unsaved')}</Badge>}
                  {CONDITION_TYPES.has(field.field_type) ? (
                    <Badge tone="muted" icon={RouteIcon}>
                      {t('rd.field.in_conditions')}
                    </Badge>
                  ) : null}
                  {field.show_if ? <span>{t('rd.field.conditional')}</span> : null}
                </span>
                {rowErrors[index] ? <span className="text-xs font-medium text-danger-fg">{rowErrors[index]}</span> : null}
              </div>
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button type="button" size="icon" variant="ghost" aria-label={t('rd.field.actions', { name })}>
                    <EllipsisVerticalIcon aria-hidden="true" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem onSelect={() => setEditing({ index, type: field.field_type })}>{t('common.edit')}</DropdownMenuItem>
                  {fields.length < MAX_FIELDS ? (
                    <DropdownMenuItem
                      onSelect={() => {
                        const copy = copyField(field, t('rd.field.copy_suffix', { lng: 'ar' }), t('rd.field.copy_suffix', { lng: 'en' }));
                        setFields([...fields.slice(0, index + 1), copy, ...fields.slice(index + 1)]);
                      }}
                    >
                      {t('rd.field.copy')}
                    </DropdownMenuItem>
                  ) : null}
                  <DropdownMenuItem disabled={index === 0} onSelect={() => move(index, -1)}>
                    <ArrowUpIcon aria-hidden="true" />
                    {t('rd.field.move_up')}
                  </DropdownMenuItem>
                  <DropdownMenuItem disabled={index === fields.length - 1} onSelect={() => move(index, 1)}>
                    <ArrowDownIcon aria-hidden="true" />
                    {t('rd.field.move_down')}
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => askRemove(index)}>
                    <Trash2Icon aria-hidden="true" />
                    {t('rd.field.delete')}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </li>
          );
        })}
      </ol>
      {fields.length >= MAX_FIELDS ? (
        <p className="text-sm text-muted-foreground">{t('rd.field.max')}</p>
      ) : (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button type="button" variant="outline" className="self-start">
              <PlusIcon aria-hidden="true" />
              {t('rd.field.add')}
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            {FIELD_TYPES.map((fieldType) => (
              <DropdownMenuItem key={fieldType} onSelect={() => setEditing({ index: null, type: fieldType })}>
                {typeLabel(fieldType)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      <p className="text-xs text-muted-foreground">{t('rd.field.in_conditions_hint')}</p>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="button" disabled={saving || !isDirty} onClick={() => void save()}>
          {saving ? t('common.saving') : t('rd.form.save')}
        </Button>
        {isDirty ? (
          <Button type="button" variant="outline" disabled={saving} onClick={() => setFields([...savedFields])}>
            {t('rd.undo_edits')}
          </Button>
        ) : null}
        {narrow ? (
          <Button type="button" variant="outline" onClick={() => setPreviewOpen(true)}>
            <EyeIcon aria-hidden="true" />
            {t('rd.form.preview_button')}
          </Button>
        ) : null}
      </div>
    </section>
  );

  const editingField = editing && editing.index !== null ? fields[editing.index]! : null;
  return (
    <>
      {narrow ? (
        list
      ) : (
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
          {list}
          <section aria-labelledby="rd-preview-heading" className="rounded-card border border-border bg-card p-4">
            <h2 id="rd-preview-heading" className="mb-3 text-base font-semibold">
              {t('rd.form.preview_title')}
            </h2>
            <FormPreview type={type} fields={previewFields(fields)} idPrefix="live" />
          </section>
        </div>
      )}
      {previewOpen ? <PreviewDialog type={type} version="draft" fields={previewFields(fields)} onClose={() => setPreviewOpen(false)} /> : null}
      {editing ? (
        <FieldEditor
          field={editingField}
          fieldType={editing.type}
          earlier={fields.slice(0, editing.index ?? fields.length)}
          filesElsewhere={fields.reduce((sum, field, i) => sum + (i !== editing.index && field.field_type === 'ATTACHMENT' ? (field.max_files ?? 1) : 0), 0)}
          usedIn={editingField?.key ? chainsUsingField(chains, editingField.key) : []}
          onClose={() => setEditing(null)}
          onSave={(field) => {
            if (editing.index === null) setFields([...fields, field]);
            else setFields(fields.map((current, i) => (i === editing.index ? field : current)));
            setEditing(null);
          }}
        />
      ) : null}
      {blocked ? (
        <FormDialog
          title={t('rd.field.delete_title', { name: blocked.name })}
          description={t('rd.field.used_in_condition', { paths: blocked.paths.join('، ') })}
          saving={false}
          failure={null}
          hasErrors={false}
          onClose={() => setBlocked(null)}
          onSubmit={() => {
            setBlocked(null);
            return false;
          }}
          submitLabel={t('rd.ok')}
        />
      ) : null}
      {removing !== null ? (
        <FormDialog
          title={t('rd.field.delete_title', { name: pick(fields[removing]!.label_ar, fields[removing]!.label_en) })}
          description={t('rd.field.delete_confirm')}
          saving={false}
          failure={null}
          hasErrors={false}
          onClose={() => setRemoving(null)}
          onSubmit={() => {
            remove(removing);
            return false;
          }}
          submitLabel={t('rd.field.delete')}
          submitVariant="destructive"
        />
      ) : null}
    </>
  );
}
