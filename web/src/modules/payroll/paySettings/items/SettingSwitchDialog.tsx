import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import type { SettingChange, SettingView } from '@/modules/settings/settingsModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { saveSettings } from './companySettings';
import { useAtOnce } from './useAtOnce';

/** Turns one company setting on or off, and says what became of it. */
export function SettingSwitchDialog({
  title,
  atOnce,
  effects,
  warning,
  submitLabel,
  change,
  seen,
  onClose,
  onFresh,
  onSaved,
}: {
  title: string;
  /** Without the question. */
  atOnce: boolean;
  effects: readonly string[];
  /** What to check before it is turned on. */
  warning?: string;
  submitLabel: string;
  change: SettingChange;
  /** The settings on the screen. */
  seen: readonly SettingView[];
  onClose: () => void;
  /** The values of now, when they are others than on the screen. */
  onFresh: (settings: SettingView[]) => void;
  onSaved: (settings: SettingView[]) => void;
}) {
  const { t } = usePayrollTranslation();
  const { t: ta } = useAdminTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    setNotice(null);
    const outcome = await saveSettings(client, seen, [change]);
    setSaving(false);
    if (outcome.kind === 'saved') {
      onSaved(outcome.settings);
      return false;
    }
    if (outcome.kind === 'failed') {
      setFailure(outcome.failure);
      return false;
    }
    if (outcome.settings) onFresh(outcome.settings);
    setNotice(
      outcome.kind === 'stale'
        ? t('paySettings.items.save.staleOne', { value: outcome.changed.map(({ key, value }) => formatSettingValue(ta, key, value)).join('') })
        : t(outcome.settings ? 'paySettings.items.save.notSaved' : 'paySettings.items.save.unknown'),
    );
    return false;
  }

  const hidden = useAtOnce(atOnce, submit);
  if (hidden) return null;

  return (
    <FormDialog title={title} saving={saving} failure={failure} hasErrors={false} onClose={onClose} onSubmit={submit} submitLabel={submitLabel}>
      {warning ? <InlineMessage tone="warning">{warning}</InlineMessage> : null}
      <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
        {effects.map((effect) => (
          <li key={effect}>{effect}</li>
        ))}
      </ul>
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {notice}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
