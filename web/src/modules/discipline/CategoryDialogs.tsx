import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { CATEGORY_NAME_MAX, type Categories, type CategoryErrors, categoryRefusal, validateCategory } from './categories';
import { disciplineApi } from './disciplineApi';
import type { ViolationCategory } from './disciplineTypes';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** Names a new category, or gives one other names. The code is made by the server and never shown. */
export function CategoryDialog({ category, code, onClose, onSaved }: { category: ViolationCategory | null; /** Rules are in it and it has no name yet. */ code?: string; onClose: () => void; onSaved: (saved: ViolationCategory) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [values, setValues] = useState({ name_ar: category?.name_ar ?? '', name_en: category?.name_en ?? '' });
  const [errors, setErrors] = useState<CategoryErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    const { errors: found, body } = validateCategory(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => (category ? disciplineApi.updateCategory(client, category.code, body) : disciplineApi.createCategory(client, code ? { ...body, code } : body)));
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
      title={t(category || code ? 'categories.renameTitle' : 'categories.newTitle')}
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
              name={`category_${key}`}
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

/** All categories of the company: named again, deleted when no rule is in them, added. One dialog at a time. */
export function CategoriesDialog({ categories, rulesIn, used, onClose }: { categories: Categories; rulesIn: (code: string) => number; /** The codes the rules carry. */ used: readonly string[]; onClose: () => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [open, setOpen] = useState<'list' | 'new' | { name: string } | { rename: ViolationCategory } | { remove: ViolationCategory }>('list');
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [inUse, setInUse] = useState(false);
  const unnamed = [...new Set(used)].filter((code) => !categories.items.some((one) => one.code === code));
  const back = () => {
    setOpen('list');
    setFailure(null);
    setInUse(false);
  };
  const saved = (one: ViolationCategory) => {
    categories.put(one);
    back();
  };

  if (open === 'new') return <CategoryDialog category={null} onClose={back} onSaved={saved} />;
  if (open !== 'list' && 'name' in open) return <CategoryDialog category={null} code={open.name} onClose={back} onSaved={saved} />;
  if (open !== 'list' && 'rename' in open) return <CategoryDialog category={open.rename} onClose={back} onSaved={saved} />;
  if (open !== 'list') {
    const gone = open.remove;
    return (
      <FormDialog
        title={t('categories.removeTitle', { name: categories.name(gone.code) })}
        description={t('categories.removeHint')}
        saving={saving}
        failure={failure}
        hasErrors={false}
        onClose={back}
        onSubmit={async () => {
          setSaving(true);
          setFailure(null);
          const outcome = await callApi(() => disciplineApi.deleteCategory(client, gone.code));
          setSaving(false);
          if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
            categories.drop(gone.code);
            back();
          } else if (outcome.failure.details.some(({ code }) => code === 'IN_USE')) setInUse(true);
          else setFailure(outcome.failure);
          return false;
        }}
        submitLabel={t('rule.removeSubmit')}
        submitVariant="destructive"
        hideSubmit={inUse}
      >
        {inUse ? (
          <InlineMessage tone="warning" role="alert">
            {t('categories.inUse')}
          </InlineMessage>
        ) : null}
      </FormDialog>
    );
  }
  return (
    <FormDialog title={t('categories.title')} description={t('categories.hint')} saving={false} failure={null} hasErrors={false} onClose={onClose} onSubmit={() => false} dismissLabel={t('categories.close')} hideSubmit>
      {categories.state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : categories.state.status === 'failed' ? (
        <ApiFailureState failure={categories.state.failure} onRetry={categories.reload} />
      ) : (
        <>
          <ul aria-label={t('categories.title')} className="flex flex-col divide-y divide-border rounded-card border border-border">
            {categories.items.map((one) => {
              const name = categories.name(one.code);
              const rules = rulesIn(one.code);
              return (
                <li key={one.code} className="flex flex-wrap items-center gap-2 p-3 text-sm">
                  <span className="min-w-0 flex-1">
                    <span className="block font-medium">{name}</span>
                    <span className="block text-xs text-muted-foreground">{t('categories.rules', { n: rules })}</span>
                  </span>
                  <Button type="button" size="sm" variant="outline" aria-label={`${t('categories.rename')} ${name}`} onClick={() => setOpen({ rename: one })}>
                    <PencilIcon aria-hidden="true" />
                    {t('categories.rename')}
                  </Button>
                  {/* One with rules is not deleted: its rules are moved first. */}
                  {rules === 0 ? (
                    <Button type="button" size="sm" variant="outline" aria-label={`${t('categories.remove')} ${name}`} onClick={() => setOpen({ remove: one })}>
                      <Trash2Icon aria-hidden="true" />
                      {t('categories.remove')}
                    </Button>
                  ) : null}
                </li>
              );
            })}
            {/* Left without a name by an older version: known by its code until somebody names it (q0189-1). */}
            {unnamed.map((code) => (
              <li key={code} className="flex flex-wrap items-center gap-2 p-3 text-sm">
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{code}</span>
                  <span className="block text-xs text-muted-foreground">{t('categories.rules', { n: rulesIn(code) })}</span>
                </span>
                <Button type="button" size="sm" variant="outline" aria-label={`${t('categories.rename')} ${code}`} onClick={() => setOpen({ name: code })}>
                  <PencilIcon aria-hidden="true" />
                  {t('categories.rename')}
                </Button>
              </li>
            ))}
          </ul>
          <div>
            <Button type="button" variant="outline" onClick={() => setOpen('new')}>
              <PlusIcon aria-hidden="true" />
              {t('categories.add')}
            </Button>
          </div>
        </>
      )}
    </FormDialog>
  );
}
