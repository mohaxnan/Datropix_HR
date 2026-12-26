import { ListOrderedIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { OptionalFields, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { FormDialog } from '../FormDialog';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { CatalogueCard, DeleteDialog, LimitedNote, SwitchDialog, useCatalogueWrite } from './CatalogueParts';
import { type Grade, cataloguesApi } from './cataloguesApi';
import { GRADE_ORDER_MAX, GRADE_ORDER_MIN, catalogueServerErrors, gradeValues, toGradeInput, validateGrade } from './cataloguesModel';

type Editing = { kind: 'form'; grade: Grade | null } | { kind: 'switch'; grade: Grade } | { kind: 'delete'; grade: Grade } | null;

/** `/people/grades` — the company's own grade ladder (T-0249 S1), in its order; one in use is switched off, never deleted. */
export function GradesPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => cataloguesApi.listGrades(client), [client]);
  const [editing, setEditing] = useState<Editing>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const limited = state.status === 'ready' ? state.data.limited : null;
  const mayWrite = useCatalogueWrite(limited);
  const grades = state.status === 'ready' ? state.data.items : [];
  const done = (message: string) => {
    setEditing(null);
    setNotice(message);
    reload();
  };
  const add = (
    <Button onClick={() => setEditing({ kind: 'form', grade: null })}>
      <PlusIcon aria-hidden="true" />
      {t('catalogue.grade.add')}
    </Button>
  );
  const empty = state.status === 'ready' && grades.length === 0;
  return (
    <>
      <PageHeader title={t('catalogue.grade.title')} subtitle={t('catalogue.grade.subtitle')} actions={mayWrite && !empty ? add : null} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {limited ? <LimitedNote /> : null}
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : empty ? (
        <EmptyState icon={ListOrderedIcon} title={t('catalogue.grade.emptyTitle')} description={t('catalogue.grade.empty')} action={mayWrite ? add : null} />
      ) : (
        <ol aria-label={t('catalogue.grade.title')} className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {grades.map((grade) => (
            <CatalogueCard
              key={grade.id}
              item={grade}
              details={
                <span className="text-muted-foreground">
                  {t('catalogue.grade.order')} <Ltr>{grade.sort_order}</Ltr>
                </span>
              }
              mayWrite={mayWrite}
              onEdit={() => setEditing({ kind: 'form', grade })}
              onSwitch={() => setEditing({ kind: 'switch', grade })}
              onDelete={() => setEditing({ kind: 'delete', grade })}
            />
          ))}
        </ol>
      )}
      {editing?.kind === 'form' ? (
        <GradeDialog grade={editing.grade} grades={grades} onClose={() => setEditing(null)} onSaved={() => done(t('catalogue.grade.saved'))} />
      ) : editing?.kind === 'switch' ? (
        <SwitchDialog
          kind="GRADE"
          item={editing.grade}
          send={() => cataloguesApi.saveGrade(client, editing.grade.id, toGradeInput(gradeValues(editing.grade, grades), !editing.grade.active))}
          onClose={() => setEditing(null)}
          onSaved={(saved) => done(t(saved.active ? 'catalogue.switchOn.done' : 'catalogue.switchOff.done'))}
        />
      ) : editing?.kind === 'delete' ? (
        <DeleteDialog
          item={editing.grade}
          remove={(id) => cataloguesApi.deleteGrade(client, id)}
          onClose={() => setEditing(null)}
          onDeleted={() => done(t('catalogue.delete.done'))}
          onSwitchOff={() => setEditing({ kind: 'switch', grade: editing.grade })}
        />
      ) : null}
    </>
  );
}

function GradeDialog({
  grade,
  grades,
  onClose,
  onSaved,
}: {
  grade: Grade | null;
  grades: readonly Grade[];
  onClose: () => void;
  onSaved: (saved: Grade) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const record = useRecordForm({
    initial: () => gradeValues(grade, grades),
    validate: validateGrade,
    send: (values) => cataloguesApi.saveGrade(client, grade?.id ?? null, toGradeInput(values, grade?.active ?? true)),
    refusals: (details) => catalogueServerErrors(details),
    onSaved,
  });
  return (
    <FormDialog
      title={grade ? t('catalogue.grade.edit', { name: pick(grade.name_ar, grade.name_en) }) : t('catalogue.grade.add')}
      description={t('catalogue.grade.formHelp')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name_ar" label={t('catalogue.nameAr')} required lang="ar" dir="rtl" maxLength={200} />
      <TextField form={record} field="name_en" label={t('catalogue.nameEn')} required lang="en" dir="ltr" maxLength={200} />
      <TextField
        form={record}
        field="sort_order"
        label={t('catalogue.grade.order')}
        hint={t('catalogue.grade.orderHint', { min: GRADE_ORDER_MIN, max: GRADE_ORDER_MAX })}
        required
        inputMode="numeric"
        dir="ltr"
        maxLength={3}
      />
      <OptionalFields summary={t('catalogue.more')} open={Boolean(grade?.code ?? record.error('code'))}>
        <TextField form={record} field="code" label={t('catalogue.code')} hint={t('catalogue.codeHint')} dir="ltr" maxLength={30} />
      </OptionalFields>
    </FormDialog>
  );
}
