import { ChevronDownIcon } from 'lucide-react';
import { type ReactNode, useId } from 'react';
import { InlineMessage, Select } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useLegalEntities } from '@/modules/payroll/payrollUi';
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

/** What is seldom needed, closed under the cards. Its content stays there while it is closed, so nothing typed in it is lost. */
export function Folded({ title, mark, children }: { title: string; /** What nobody may miss although it is closed. */ mark?: string | null; children: ReactNode }) {
  return (
    <details className="group rounded-card border border-border bg-card">
      <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 px-4 py-2.5 text-sm font-semibold md:px-6 [&::-webkit-details-marker]:hidden">
        <ChevronDownIcon aria-hidden="true" className="size-4 shrink-0 transition-transform group-open:rotate-180 motion-reduce:transition-none" />
        <span>{title}</span>
        {mark ? <span className="font-normal text-muted-foreground">{mark}</span> : null}
      </summary>
      <div className="flex flex-col gap-4 border-t border-border p-4 md:p-6">{children}</div>
    </details>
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
  legal_entity_id: string;
  name_ar: string;
  name_en: string | null;
  active: boolean;
}

/** The pay group the cards under it are for; '' = the one of the address is not there, which is said. With several legal entities each group names its own: their main groups are called the same. */
export function GroupSelect({ groups, value, disabled, onChange }: { groups: readonly NamedGroup[]; value: string; disabled: boolean; onChange: (id: string) => void }) {
  const { t } = useEosTranslation();
  const pick = usePick();
  const id = useId();
  const entities = useLegalEntities();
  const several = new Set(groups.map(({ legal_entity_id }) => legal_entity_id)).size > 1;
  const entityOf = (group: NamedGroup) => (several && entities.list.some((one) => one.id === group.legal_entity_id) ? ` — ${entities.name(group.legal_entity_id)}` : '');
  return (
    <div className="flex max-w-sm flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium">
        {t('settings.group')}
      </label>
      <Select id={id} className="max-md:h-11" value={value} disabled={disabled} onChange={({ target }) => onChange(target.value)}>
        {value ? null : <option value="">{t('settings.pickGroup')}</option>}
        {groups.map((group) => (
          <option key={group.pay_group_id} value={group.pay_group_id}>
            {pick(group.name_ar, group.name_en ?? '')}
            {entityOf(group)}
            {group.active ? '' : ` (${t('settings.groupOff')})`}
          </option>
        ))}
      </Select>
      {value ? null : (
        <InlineMessage tone="warning" role="status">
          {t('settings.groupGone')}
        </InlineMessage>
      )}
    </div>
  );
}
