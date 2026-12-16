import { type Dispatch, type SetStateAction, useState } from 'react';

/**
 * "This field is required" goes away when its field changes, not at the next save (T-0184). The
 * changed fields lose their error; `related` names other fields whose error no longer applies then.
 */
export function useClearedErrors<V extends object, E extends object>(
  values: V,
  setErrors: Dispatch<SetStateAction<E>>,
  related: Partial<Record<keyof V, readonly string[]>> = {},
): void {
  const [seen, setSeen] = useState(values);
  if (seen === values) return;
  setSeen(values);
  const changed = (Object.keys(values) as Array<keyof V>).filter((key) => values[key] !== seen[key]);
  const cleared = new Set<string>(changed.flatMap((key) => [String(key), ...(related[key] ?? [])]));
  if (cleared.size === 0) return;
  setErrors((errors) =>
    Object.keys(errors).some((key) => cleared.has(key))
      ? (Object.fromEntries(Object.entries(errors).filter(([key]) => !cleared.has(key))) as E)
      : errors,
  );
}
