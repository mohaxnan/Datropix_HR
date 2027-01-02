import { useId, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { type ChangeOutcome, calcSettingsApi, changeSettings } from '../calcSettings/calcSettingsApi';
import { type Setting, hasChoice, isInherited, offeredOf, valueOf } from '../calcSettings/calcSettingsModel';
import { useValueText } from '../calcSettings/calcSettingsUi';
import { isUnsure } from '../correctionModel';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { DrawerSection } from './drawerParts';

/** The differences inside a month, as the pay group has them. Each choice says whether it changes what is paid: only the raise does. */
const SPLITS = ['joiner_difference', 'paid_leave_difference', 'salary_change_in_month'] as const satisfies readonly Setting[];
type Split = (typeof SPLITS)[number];

/** The choices of one pay group, until they are saved with the rest of the drawer. `groupId` null = not this reader's to change. */
export function useSplitChoice(groupId: string | null) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(async () => (groupId ? await calcSettingsApi.read(client, groupId) : { data: null, response: new Response() }), [client, groupId]);
  const [wanted, setWanted] = useState<Partial<Record<Split, string>>>({});
  /** A save had no answer: whether the group has the choice is not known until another one is answered. */
  const [lost, setLost] = useState(false);
  const settings = state.status === 'ready' ? state.data : null;
  const changed = settings ? SPLITS.filter((split) => wanted[split] !== undefined && wanted[split] !== valueOf(settings, split)) : [];
  return {
    state,
    reload,
    settings,
    valueOf: (split: Split) => wanted[split] ?? (settings ? valueOf(settings, split) : ''),
    choose: (split: Split, value: string) => setWanted((prev) => ({ ...prev, [split]: value })),
    changed: changed.length > 0,
    lost,
    /** Only the choices made here change what the group states. null = saved. */
    save: async (): Promise<Extract<ChangeOutcome, { ok: false }> | null> => {
      // After a lost answer everything chosen is sent, also what looks like the value in force: that may have changed.
      const sent = lost ? SPLITS.filter((split) => wanted[split] !== undefined) : changed;
      if (!groupId || sent.length === 0) return null;
      const outcome = await changeSettings(client, groupId, Object.fromEntries(sent.map((split) => [split, wanted[split]!])));
      if (outcome.ok) {
        setLost(false);
        return null;
      }
      if (!outcome.unread && isUnsure(outcome.failure)) {
        setLost(true);
        // What holds now, without taking the choice off the screen; when it cannot be read, what was read before stays.
        const now = await callApi(() => calcSettingsApi.read(client, groupId));
        if (now.ok) setData(now.data);
      }
      return outcome;
    },
  };
}

/** The part of the drawer. It holds for everybody who opens the runs of the group, unlike the rest of the drawer. */
export function SplitSection({ choice }: { choice: ReturnType<typeof useSplitChoice> }) {
  const { t } = usePayrollTranslation();
  const text = useValueText();
  const id = useId();
  const { state, settings } = choice;
  const shown = settings ? SPLITS.filter((split) => hasChoice(settings, split)) : [];
  if (state.status === 'ready' && shown.length === 0) return null;
  return (
    <DrawerSection title={t('tools.customise.split')} hint={t('tools.customise.splitHint')}>
      {state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={choice.reload} headingLevel={3} /> : null}
      {settings
        ? shown.map((split) => (
            <fieldset key={split} aria-describedby={`${id}-${split}-not ${id}-${split}`} className="mt-3 text-sm first-of-type:mt-1">
              <legend className="font-semibold">{t(`calc.${split}.title`)}</legend>
              <p id={`${id}-${split}-not`} className="text-xs text-muted-foreground">
                {t(`calc.${split}.not`)}
              </p>
              {offeredOf(settings, split).map((value) => (
                <label key={value} className="flex cursor-pointer items-start gap-3 py-1.5 max-md:min-h-11">
                  <input
                    type="radio"
                    name={`split-${split}`}
                    className="mt-0.5 size-4 shrink-0 accent-primary"
                    checked={choice.valueOf(split) === value}
                    onChange={() => choice.choose(split, value)}
                    aria-labelledby={`${id}-${split}-${value}`}
                    aria-describedby={`${id}-${split}-${value}-about`}
                  />
                  <span>
                    <span id={`${id}-${split}-${value}`}>{text.label(split, value)}</span>
                    <span id={`${id}-${split}-${value}-about`} className="block text-xs text-muted-foreground">
                      {text.about(split, value)}
                    </span>
                  </span>
                </label>
              ))}
              <p id={`${id}-${split}`} className="mt-1 text-xs text-muted-foreground">
                {t('tools.customise.splitNext')}
                {isInherited(settings, split) ? ` ${t('tools.customise.splitInherited')}` : ''}
              </p>
            </fieldset>
          ))
        : null}
    </DrawerSection>
  );
}
