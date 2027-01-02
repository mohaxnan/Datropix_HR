import { type ReactNode, useId } from 'react';
import { InlineMessage, Select } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useEosTranslation } from '../useEosTranslation';

/** What became of the last change, where it was made. */
export type Said = { tone: 'success' | 'warning' | 'danger'; text: string } | null;

export function SaidLine({ said }: { said: Said }) {
  return (
    <div role={said?.tone === 'danger' ? 'alert' : 'status'} aria-live="polite" className="empty:hidden">
      {said ? <InlineMessage tone={said.tone}>{said.text}</InlineMessage> : null}
    </div>
  );
}

/** Stored, and nothing reads it yet. */
export function ComingChip() {
  const { t } = useEosTranslation();
  return <span className="rounded-badge border border-border bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground">{t('settings.coming')}</span>;
}

/** One switch of the company. `coming`: it has no effect yet, so it is not offered and never looks active. */
export function SwitchCard({ title, about, checked, coming, disabled, said, onChange, children }: { title: string; about: string; checked: boolean; coming: boolean; disabled: boolean; said: Said; onChange: (on: boolean) => void; children?: ReactNode }) {
  const { t } = useEosTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 md:px-6">
      <div className="flex items-start gap-3">
        <Switch aria-labelledby={id} aria-describedby={`${id}-about`} className="mt-0.5" checked={checked && !coming} disabled={disabled || coming} onCheckedChange={onChange} />
        <div className="min-w-0">
          <h2 className="flex flex-wrap items-center gap-2 text-sm font-semibold">
            <span id={id}>{title}</span>
            {coming ? <ComingChip /> : null}
          </h2>
          <p id={`${id}-about`} className="text-sm text-muted-foreground">
            {about} {coming ? t('settings.comingText') : null}
          </p>
        </div>
      </div>
      {children}
      <SaidLine said={said} />
    </section>
  );
}

interface NamedGroup {
  pay_group_id: string;
  name_ar: string;
  name_en: string | null;
  active: boolean;
}

/** The pay group the cards under it are for. */
export function GroupSelect({ groups, value, disabled, onChange }: { groups: readonly NamedGroup[]; value: string; disabled: boolean; onChange: (id: string) => void }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const id = useId();
  return (
    <div className="flex max-w-sm flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium">
        {t('settings.group')}
      </label>
      <Select id={id} className="max-md:h-11" value={value} disabled={disabled} onChange={({ target }) => onChange(target.value)}>
        {groups.map((group) => (
          <option key={group.pay_group_id} value={group.pay_group_id}>
            {pick(group.name_ar, group.name_en ?? '')}
            {group.active ? '' : ` (${t('settings.groupOff')})`}
          </option>
        ))}
      </Select>
    </div>
  );
}
