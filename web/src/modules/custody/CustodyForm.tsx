import { PlusIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import type { ApiFailure, CallOutcome } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { ACCESSORY_MAX, type Errors, addAccessory, refusalOf, serverFieldError } from './custodyModel';
import { useCustodyTranslation } from './useCustodyTranslation';

// What every custody form shares: saving with the server's refusals in words, and the accessories.

export const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** Saves, folding field problems of the server into the form (`fieldOf` maps server → form field). */
export function useSave<V extends object>() {
  const [errors, setErrors] = useState<Errors<Extract<keyof V, string>>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The whole action is refused: a key of `refused.*`. Trying again cannot help. */
  const [refused, setRefused] = useState<string | null>(null);
  async function save<T>(
    run: () => Promise<CallOutcome<T>>,
    onDone: (data: T) => void,
    fieldOf: (server: string) => keyof V | undefined = (server) => server as keyof V,
  ): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await run();
    setSaving(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return false;
    }
    const refusal = refusalOf(outcome.failure.details);
    if (refusal) {
      setRefused(refusal);
      return false;
    }
    const fields: Errors<Extract<keyof V, string>> = {};
    for (const detail of outcome.failure.details) {
      const mapped = serverFieldError(detail);
      const key = mapped ? fieldOf(mapped.field) : undefined;
      if (mapped && key) fields[key as Extract<keyof V, string>] = mapped.key;
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }
  return { errors, setErrors, saving, failure, refused, save };
}

/** `stale`: the server refused because the record is another one now, so the list behind is read again. */
export type OnClose = (stale?: boolean) => void;

export function CustodyForm({
  state,
  onClose,
  hideSubmit,
  children,
  ...dialog
}: {
  state: { errors: object; saving: boolean; failure: ApiFailure | null; refused: string | null };
  title: string;
  description?: ReactNode;
  onClose: OnClose;
  onSubmit: () => Promise<boolean> | boolean;
  submitLabel: string;
  submitVariant?: 'default' | 'destructive';
  dismissLabel?: string;
  hideSubmit?: boolean;
  children?: ReactNode;
}) {
  const { t } = useCustodyTranslation();
  const refused = state.refused;
  return (
    <FormDialog
      {...dialog}
      saving={state.saving}
      failure={state.failure}
      hasErrors={Object.keys(state.errors).length > 0}
      hideSubmit={hideSubmit || refused !== null}
      onClose={() => onClose(refused !== null)}
    >
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(`refused.${refused}`)}
        </InlineMessage>
      ) : (
        children
      )}
    </FormDialog>
  );
}

function Tick({ label, checked, onChange }: { label: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="checkbox" className="size-4 accent-primary" checked={checked} onChange={(event) => onChange(event.target.checked)} />
      <span className="wrap-anywhere">{label}</span>
    </label>
  );
}

/** What goes with the item: the usual ones of its type to tick, and others by name. */
export function AccessoriesField({
  usual,
  value,
  onChange,
  hint,
}: {
  usual: readonly string[];
  value: readonly string[];
  onChange: (value: string[]) => void;
  hint?: string;
}) {
  const { t } = useCustodyTranslation();
  const [typed, setTyped] = useState('');
  const [error, setError] = useState<string | null>(null);
  // One that was added and unticked stays in the list, to be ticked again.
  const [added, setAdded] = useState<string[]>([]);
  const options = [...new Set([...usual, ...added, ...value])];
  function add() {
    const next = addAccessory(value, typed);
    setError(next.error);
    if (next.error || next.list.length === value.length) return;
    setAdded((names) => [...names, next.list.at(-1)!]);
    onChange(next.list);
    setTyped('');
  }
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">{t('field.accessories')}</legend>
      {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
      {options.map((name) => (
        <Tick
          key={name}
          label={name}
          checked={value.includes(name)}
          onChange={(on) => onChange(on ? options.filter((other) => other === name || value.includes(other)) : value.filter((other) => other !== name))}
        />
      ))}
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <Field label={t('field.accessoryAdd')} error={error ? t(error) : undefined}>
            {(control) => (
              <Input
                {...control}
                name="accessory"
                maxLength={ACCESSORY_MAX}
                value={typed}
                onChange={(event) => setTyped(event.target.value)}
                onKeyDown={(event) => {
                  // Enter adds the name; it does not send the form.
                  if (event.key !== 'Enter') return;
                  event.preventDefault();
                  add();
                }}
              />
            )}
          </Field>
        </div>
        <Button type="button" variant="outline" disabled={!typed.trim()} onClick={add}>
          <PlusIcon aria-hidden="true" />
          {t('field.accessoryAddButton')}
        </Button>
      </div>
    </fieldset>
  );
}

/** Which of the accessories handed over did not come back. Nothing to ask when there were none. */
export function MissingField({ handedOver, value, onChange }: { handedOver: readonly string[]; value: readonly string[]; onChange: (value: string[]) => void }) {
  const { t } = useCustodyTranslation();
  if (handedOver.length === 0) return null;
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">{t('field.missing')}</legend>
      <p className="text-xs text-muted-foreground">{t('field.missingHint')}</p>
      {handedOver.map((name) => (
        <Tick
          key={name}
          label={name}
          checked={value.includes(name)}
          onChange={(on) => onChange(on ? [...value, name] : value.filter((other) => other !== name))}
        />
      ))}
    </fieldset>
  );
}
