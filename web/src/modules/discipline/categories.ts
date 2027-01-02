import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { disciplineApi } from './disciplineApi';
import type { ViolationCategory } from './disciplineTypes';

/** A name of a category, as the server takes it. */
export const CATEGORY_NAME_MAX = 100;

/**
 * The categories of the company with their names (T-0299). A rule and a violation carry only the code: it is shown when the names
 * cannot be read, never while they are on their way.
 */
export function useCategories() {
  const client = useApiClient();
  const pick = usePick();
  const { state, reload, setData } = useApiLoad(() => disciplineApi.listCategories(client), [client]);
  const items: readonly ViolationCategory[] = state.status === 'ready' ? state.data.items : [];
  return {
    state,
    items,
    reload,
    /** A new or renamed one, without reading the list again. */
    put: (one: ViolationCategory) => void setData({ items: items.some(({ code }) => code === one.code) ? items.map((old) => (old.code === one.code ? one : old)) : [...items, one] }),
    drop: (code: string) => void setData({ items: items.filter((one) => one.code !== code) }),
    name: (code: string): string => {
      const found = items.find((one) => one.code === code);
      return found ? pick(found.name_ar, found.name_en) : state.status === 'loading' ? '…' : code;
    },
  };
}
export type Categories = ReturnType<typeof useCategories>;

export interface CategoryNames {
  name_ar: string;
  name_en: string;
}
export type CategoryErrors = Partial<Record<keyof CategoryNames, string>>;

export function validateCategory(values: CategoryNames): { errors: CategoryErrors; body: CategoryNames } {
  const body = { name_ar: values.name_ar.trim(), name_en: values.name_en.trim() };
  const errors: CategoryErrors = {};
  for (const key of ['name_ar', 'name_en'] as const) {
    if (!body[key]) errors[key] = 'form.required';
    else if ([...body[key]].length > CATEGORY_NAME_MAX) errors[key] = 'form.tooLong';
  }
  return { errors, body };
}

export function categoryRefusal(failure: ApiFailure): CategoryErrors {
  const errors: CategoryErrors = {};
  for (const { field, code } of failure.details) if (field === 'name_ar' || field === 'name_en') errors[field] = code === 'DUPLICATE' ? 'categories.duplicate' : 'form.invalid';
  return errors;
}
