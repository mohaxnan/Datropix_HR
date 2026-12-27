import { Field } from '@/components/ui/field';

const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** A free text kept with a decision or an opinion (counted by the server in characters, at most `maxLength`). */
export function ReasonField({
  label,
  hint,
  error,
  value,
  maxLength,
  required = true,
  onChange,
}: {
  label: string;
  hint?: string;
  error?: string;
  value: string;
  maxLength: number;
  required?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} hint={hint} error={error} required={required}>
      {(control) => (
        <textarea
          {...control}
          name="reason"
          dir="auto"
          rows={3}
          maxLength={maxLength}
          className={textareaClasses}
          value={value}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </Field>
  );
}
