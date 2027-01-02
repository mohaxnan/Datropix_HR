import { HistoryIcon } from 'lucide-react';
import { Fragment, type ReactNode, useEffect, useMemo, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, DeniedState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { OvertimeDayRuns, OvertimeDayWarning } from './OvertimeDayHelp';
import { SettingControl, formatSettingValue } from './SettingControl';
import { useLeaveTypeNames } from './useLeaveTypeNames';
import { SettingsHistory } from './SettingsHistory';
import {
  ATTENDANCE_SOURCE_KEY,
  DEDUCTING,
  DEDUCTION_KEYS,
  OUTSIDE_WINDOW_PERMISSION,
  OVERTIME_DAY_KEY,
  PRIVACY_CONTACT_KEY,
  REQUEST_WINDOW_KEYS,
  SELF_PUNCH_KEY,
  type Drafts,
  type SettingChange,
  type SettingView,
  changesFor,
  dependentsAfterDeciding,
  errorsByKey,
  i18nKeyOf,
  LEAVE_TYPES_KEY,
  isShown,
  privacyContactMissing,
  shownIsDefault,
  shownValue,
} from './settingsModel';
import { AFFECTS, type SectionDef, rememberRecent, sectionDef } from './settingsSections';
import { SectionHeader, SectionLinks, useChangerName, usePermissionLabel } from './settingsUi';

/** How long a setting stays highlighted after arriving from search (spec 08 §1). */
const HIGHLIGHT_MS = 2000;

/** What a section shown elsewhere brings itself (the payroll settings, T-0280): its head, its headings and what stands at its end. */
export interface SectionFrame {
  head: (actions?: ReactNode) => ReactNode;
  /** Headings with their keys, in order. A key that none of them names still comes, last and without a heading. */
  parts: ReadonlyArray<{ title: string; about?: string; keys: readonly string[] }>;
  /** In the place of the denied state, for a page that shows something of its own in the head. */
  denied?: ReactNode;
  /** In the place of the links to the managed lists. */
  end: ReactNode;
}

/**
 * `/admin/settings/<section>` — the key/value page of one hub section (spec 08 §2.2): the keys of its
 * groups with default / changed / last change / "affects", a before → after review before saving,
 * the change history, read-only mode when the caller may only read, and links to the managed lists.
 */
export function SettingsSectionPage({ def, frame }: { def: SectionDef; frame?: SectionFrame }) {
  const { t } = useAdminTranslation();
  const head = frame?.head ?? ((actions?: ReactNode) => <SectionHeader def={def} actions={actions} />);
  const client = useApiClient();
  const dates = useDateFormatters();
  const changerName = useChangerName();
  const permissionLabel = usePermissionLabel();
  const permissions = usePermissions();
  const search = useLocationSearch();
  const focusKey = useMemo(() => new URLSearchParams(search).get('focus'), [search]);
  const { state, reload, setData } = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  const [drafts, setDrafts] = useState<Drafts>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [reviewing, setReviewing] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [highlight, setHighlight] = useState<string | null>(null);

  useEffect(() => rememberRecent(def.section), [def.section]);

  const settings = useMemo(
    () => (state.status === 'ready' ? state.data.settings.filter((s) => def.groups.includes(s.group)) : []),
    [state, def.groups],
  );
  const keys = useMemo(() => settings.map((s) => s.key), [settings]);
  // A key that means nothing with the other values on screen is hidden, and its unsaved value is not sent (T-0252 S3).
  const shown = dependentsAfterDeciding(settings).filter((setting) => isShown(setting, settings, drafts));
  const pending = changesFor(shown, drafts);
  const leaveTypes = useLeaveTypeNames(keys.includes(LEAVE_TYPES_KEY));
  const readOnly = settings.length > 0 && settings.every((s) => !s.can_change);

  // Leaving with unsaved changes: the browser's own "leave site?" prompt.
  useEffect(() => {
    if (pending.length === 0) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [pending.length]);

  // Arriving from search: scroll to the setting, move focus to its control, highlight it briefly.
  const ready = state.status === 'ready';
  useEffect(() => {
    if (!ready || !focusKey) return;
    const box = document.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusKey)}"]`);
    if (!box) return;
    // A read-only setting has no control: focus its box (tabIndex -1) so the arrival is announced.
    const control = box.querySelector<HTMLElement>(
      'input:not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled])',
    );
    box.scrollIntoView({ block: 'center' });
    (control ?? box).focus({ preventScroll: true });
    setHighlight(focusKey);
    const timer = window.setTimeout(() => setHighlight(null), HIGHLIGHT_MS);
    return () => window.clearTimeout(timer);
  }, [ready, focusKey]);

  const historyButton = (
    <Button type="button" variant="outline" onClick={() => setHistoryOpen(true)} disabled={keys.length === 0}>
      <HistoryIcon className="size-4" aria-hidden="true" />
      {t('settings.history')}
    </Button>
  );

  if (state.status === 'loading') {
    return (
      <>
        {head()}
        <LoadingState lines={6} />
      </>
    );
  }
  if (state.status === 'failed') {
    return (
      <>
        {head()}
        <ApiFailureState failure={state.failure} onRetry={reload} />
      </>
    );
  }

  // No key listed and no right that reads this section's groups (the server rule: settings read, settings
  // update, or the section's change right) → a deep link the caller may not open: the denied pattern,
  // nothing about the section shown (spec 08 §1, D1). A readable section without keys
  // still explains itself below.
  const mayReadKeys =
    permissions.can(PERMISSION.settingsRead) ||
    permissions.can(PERMISSION.settingsUpdate) ||
    (def.changeCode !== null && permissions.can(def.changeCode));
  if (settings.length === 0 && !mayReadKeys) {
    return (
      <>
        {head()}
        {frame?.denied === undefined ? <DeniedState /> : frame.denied}
      </>
    );
  }

  const weekStartSetting = state.data.settings.find((s) => s.key === 'work.week_start');
  const weekStart = weekStartSetting ? Number(shownValue(weekStartSetting, drafts)) : 7;
  const groups = def.groups.filter((group) => settings.some((s) => s.group === group));
  const named = new Set(frame?.parts.flatMap(({ keys: own }) => own));
  const blocks: Array<{ id: string; title: string | null; about?: string; items: SettingView[] }> = frame
    ? [
        ...frame.parts.map(({ title, about, keys: own }) => ({ id: title, title, about, items: shown.filter((s) => own.includes(s.key)) })),
        { id: 'rest', title: null, items: shown.filter((s) => !named.has(s.key)) },
      ].filter(({ items }) => items.length > 0)
    : groups.map((group) => ({ id: group, title: groups.length > 1 ? t(`settings.group.${group}`) : null, items: shown.filter((s) => s.group === group) }));

  function setDraft(key: string, value: unknown) {
    setSaved(false);
    setDrafts((prev) => ({ ...prev, [key]: { value } }));
  }

  function discard() {
    setDrafts({});
    setErrors({});
    setFailure(null);
  }

  async function save(changes: SettingChange[]) {
    setReviewing(false);
    setSaving(true);
    setFailure(null);
    setErrors({});
    const outcome = await callApi(() => client.PATCH('/v1/tenancy/settings', { body: { changes } }));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      setErrors(errorsByKey(outcome.failure.details, changes));
      return;
    }
    // The PATCH answer lists only the groups the caller may read: keep the others as they were.
    const fresh = new Map(outcome.data.settings.map((s) => [s.key, s]));
    setData({ settings: state.status === 'ready' ? state.data.settings.map((s) => fresh.get(s.key) ?? s) : outcome.data.settings });
    setDrafts({});
    setSaved(true);
  }

  function details(setting: SettingView) {
    const affects = AFFECTS[setting.key];
    const lines = [];
    if (affects) lines.push(<p key="affects">{t('settings.used_by', { list: t(`hub.affects.${affects}`) })}</p>);
    if (REQUEST_WINDOW_KEYS.has(setting.key)) {
      lines.push(<p key="override">{t('settings.request_window_override', { permission: permissionLabel(OUTSIDE_WINDOW_PERMISSION) })}</p>);
    }
    if (setting.changed_at) {
      lines.push(
        <p key="last">
          {t('settings.last_change', { date: dates.instant(setting.changed_at), name: changerName(setting.changed_by) })}
        </p>,
      );
    }
    return lines.length > 0 ? lines : undefined;
  }

  const label = (key: string) => t(`settings.key.${i18nKeyOf(key)}.label`, { defaultValue: key });
  const byKey = new Map(settings.map((s) => [s.key, s]));
  const reviewValue = (setting: SettingView, value: unknown, isDefault: boolean) => {
    const text = formatSettingValue(t, setting.key, value, leaveTypes);
    return isDefault ? t('settings.review.default', { value: text }) : text;
  };
  const startsDeducting = pending.some((change) => DEDUCTION_KEYS.has(change.key) && DEDUCTING.has(change.value));
  const source = pending.find((change) => change.key === ATTENDANCE_SOURCE_KEY);
  const overtimeDay = pending.find((change) => change.key === OVERTIME_DAY_KEY);
  const touchesSecurity = pending.some((change) => byKey.get(change.key)?.group === 'SECURITY');
  // Self-punch on with no privacy contact (u648-10): said on both pages that show one of the two keys, and on review.
  const contactMissing = (byKey.has(SELF_PUNCH_KEY) || byKey.has(PRIVACY_CONTACT_KEY)) && privacyContactMissing(state.data.settings, drafts);
  const contactHref = byKey.has(PRIVACY_CONTACT_KEY) ? null : `${sectionDef('GENERAL')?.href ?? ''}?focus=${encodeURIComponent(PRIVACY_CONTACT_KEY)}`;
  const contactWarning = contactMissing ? (
    <InlineMessage tone="warning">
      {t('settings.privacy_contact_missing.text')}{' '}
      {contactHref ? (
        <Link href={contactHref} className="font-medium underline underline-offset-4">
          {t('settings.privacy_contact_missing.link')}
        </Link>
      ) : null}
    </InlineMessage>
  ) : null;

  return (
    <>
      {head(keys.length > 0 ? historyButton : undefined)}
      {def.changeCode ? (
        <p className="mb-4 text-xs text-muted-foreground">
          {t('settings.controlled_by', { permission: permissionLabel(def.changeCode) })}
        </p>
      ) : null}
      {readOnly && def.changeCode ? (
        <InlineMessage className="mb-6">{t('settings.readonly_by', { permission: permissionLabel(def.changeCode) })}</InlineMessage>
      ) : null}

      {settings.length === 0 ? <InlineMessage className="mb-6">{t('settings.no_keys')}</InlineMessage> : null}
      <form
        hidden={settings.length === 0}
        noValidate
        aria-labelledby="settings-section-title"
        aria-busy={saving}
        onSubmit={(event) => {
          event.preventDefault();
          if (pending.length > 0) setReviewing(true);
        }}
        className="flex flex-col gap-6"
      >
        <h2 id="settings-section-title" className="sr-only">
          {t(`hub.section.${def.section}`)}
        </h2>
        <div role="status" aria-live="polite">
          {saved ? <InlineMessage tone="success">{t('settings.saved')}</InlineMessage> : null}
        </div>
        {contactWarning}
        {blocks.map(({ id, title, about, items }) => (
          <Fragment key={id}>
            {title ? <h3 className="text-lg font-semibold">{title}</h3> : null}
            {about ? <p className="-mt-5 text-sm text-muted-foreground">{about}</p> : null}
            {items.map((setting) => (
              <SettingControl
                key={setting.key}
                setting={setting}
                value={shownValue(setting, drafts)}
                isDefault={shownIsDefault(setting, drafts)}
                weekStart={weekStart}
                readOnly={!setting.can_change}
                busy={saving}
                errorCode={errors[setting.key]}
                onChange={(value) => setDraft(setting.key, value)}
                onRestoreDefault={() => setDraft(setting.key, null)}
                details={details(setting)}
                leaveTypes={leaveTypes}
                highlighted={highlight === setting.key}
              />
            ))}
          </Fragment>
        ))}
        {failure ? <SaveFailureMessage failure={failure} /> : null}
        {!readOnly && pending.length > 0 ? (
          <div
            data-sticky-actions
            className="sticky bottom-0 flex flex-wrap items-center gap-3 border-t border-border bg-background py-4"
          >
            <p className="text-sm text-muted-foreground">{t('settings.unsaved')}</p>
            <div className="ms-auto flex flex-wrap gap-2">
              <Button type="submit" disabled={saving}>
                {saving ? t('common.saving') : t('settings.save')}
              </Button>
              <Button type="button" variant="outline" onClick={discard} disabled={saving}>
                {t('settings.discard')}
              </Button>
            </div>
          </div>
        ) : null}
      </form>

      {frame ? frame.end : <SectionLinks def={def} />}

      <Dialog open={reviewing} onOpenChange={setReviewing}>
        <DialogContent closeLabel={t('common.close')}>
          <DialogTitle>{t('settings.review.title')}</DialogTitle>
          <DialogDescription>{t('settings.review.intro')}</DialogDescription>
          <ul className="flex flex-col gap-2 text-sm">
            {pending.map((change) => {
              const setting = byKey.get(change.key);
              if (!setting) return null;
              const after = change.value === null ? setting.default_value : change.value;
              const affects = AFFECTS[change.key];
              return (
                <li key={change.key} className="flex flex-col gap-0.5">
                  <span>
                    {t('settings.review.line', {
                      label: label(change.key),
                      before: reviewValue(setting, setting.value, setting.is_default),
                      after: reviewValue(setting, after, change.value === null),
                      interpolation: { escapeValue: false },
                    })}
                  </span>
                  {affects ? (
                    <span className="text-xs text-muted-foreground">
                      {t('settings.used_by', { list: t(`hub.affects.${affects}`) })}
                    </span>
                  ) : null}
                </li>
              );
            })}
          </ul>
          {startsDeducting ? <InlineMessage tone="warning">{t('settings.review.deduction')}</InlineMessage> : null}
          {source ? (
            <InlineMessage>
              {source.value === null || source.value === 'CONFIRMED_SHEET' ? <p className="font-semibold">{t('settings.attendance_source.confirm')}</p> : null}
              <p>{t('settings.attendance_source.runs')}</p>
            </InlineMessage>
          ) : null}
          {overtimeDay?.value === 'CONTRACT' ? <OvertimeDayWarning /> : null}
          {overtimeDay ? <OvertimeDayRuns /> : null}
          {touchesSecurity ? <InlineMessage>{t('settings.review.security')}</InlineMessage> : null}
          {contactMissing && pending.some((change) => change.key === SELF_PUNCH_KEY || change.key === PRIVACY_CONTACT_KEY) ? (
            <InlineMessage tone="warning">{t('settings.privacy_contact_missing.text')}</InlineMessage>
          ) : null}
          <DialogFooter>
            <Button variant="outline" onClick={() => setReviewing(false)} autoFocus>
              {t('common.cancel')}
            </Button>
            <Button onClick={() => void save(pending)}>{t('settings.review.save', { count: pending.length })}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <SettingsHistory open={historyOpen} onOpenChange={setHistoryOpen} keys={keys} leaveTypes={leaveTypes} />
    </>
  );
}
