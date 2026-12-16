import { type ComponentProps, type ReactNode, useState } from 'react';
import { Field, Input, Select, focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { usePeopleTranslation } from '../usePeopleTranslation';

/** What a field needs from `useRecordForm`. */
interface TextForm<K extends string> {
  values: Record<K, unknown>;
  error: (field: K) => string | undefined;
  set: (field: K, value: never) => void;
}

type InputProps = Pick<ComponentProps<'input'>, 'type' | 'dir' | 'inputMode' | 'maxLength' | 'placeholder' | 'min' | 'max' | 'lang'>;

/** One labelled text (or date) input of a short form. */
export function TextField<K extends string>({
  form,
  field,
  label,
  hint,
  required,
  ...input
}: { form: TextForm<K>; field: K; label: string; hint?: ReactNode; required?: boolean } & InputProps) {
  return (
    <Field label={label} hint={hint} required={required} error={form.error(field)}>
      {(control) => (
        <Input
          {...control}
          {...input}
          name={field}
          autoComplete="off"
          value={String(form.values[field] ?? '')}
          onChange={(event) => form.set(field, event.target.value as never)}
        />
      )}
    </Field>
  );
}

/** One labelled choice from a fixed list; nothing is chosen for the user. */
export function ChoiceField<K extends string>({
  form,
  field,
  label,
  hint,
  required,
  options,
  withoutEmpty,
  emptyLabel,
}: {
  form: TextForm<K>;
  field: K;
  label: string;
  hint?: ReactNode;
  required?: boolean;
  options: ReadonlyArray<{ value: string; label: string }>;
  withoutEmpty?: boolean;
  /** The choice without a value; "Choose…" when nothing else is said. */
  emptyLabel?: string;
}) {
  const { t } = usePeopleTranslation();
  return (
    <Field label={label} hint={hint} required={required} error={form.error(field)}>
      {(control) => (
        <Select
          {...control}
          name={field}
          value={String(form.values[field] ?? '')}
          onChange={(event) => form.set(field, event.target.value as never)}
        >
          {withoutEmpty ? null : <option value="">{emptyLabel ?? t('form.choose')}</option>}
          {options.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

/**
 * Fields nobody has to fill in, behind one line. `open` opens it (a value is there, or an error was
 * found inside); after that only the user closes it, so nothing folds up while he types.
 */
export function OptionalFields({ summary, open, children }: { summary: string; open: boolean; children: ReactNode }) {
  const [shown, setShown] = useState(open);
  const [asked, setAsked] = useState(open);
  if (open !== asked) {
    setAsked(open);
    if (open) setShown(true);
  }
  return (
    <details open={shown} onToggle={(event) => setShown(event.currentTarget.open)} className="rounded-input border border-border">
      <summary className={cn('cursor-pointer rounded-input px-3 py-2 text-sm font-medium', focusRingClasses)}>{summary}</summary>
      <div className="grid grid-cols-1 gap-4 p-3 pt-1 sm:grid-cols-2">{children}</div>
    </details>
  );
}
