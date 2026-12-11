import { Tabs } from 'radix-ui';
import { useEffect, useMemo, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { SettingControl } from './SettingControl';
import {
  type Drafts,
  GROUP_ORDER,
  type SettingChange,
  type SettingGroup,
  type SettingView,
  changesFor,
  errorsByKey,
  shownIsDefault,
  shownValue,
} from './settingsModel';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

const groupTriggerClasses =
  'inline-flex h-(--control-height) shrink-0 items-center rounded-input px-3 text-sm font-medium text-muted-foreground outline-none transition-colors hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background data-[state=active]:bg-sidebar-accent data-[state=active]:text-sidebar-accent-foreground';

/**
 * `/admin/settings` — company settings (spec §7), grouped, each with description + default + "changed"
 * marker; saved per group (ux/02-company-admin.md §4). Security changes ask for confirmation first.
 */
export function SettingsPage() {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const readOnly = !can(PERMISSION.settingsUpdate);
  const { state, reload, setData } = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  const [group, setGroup] = useState<SettingGroup>('GENERAL');
  const [drafts, setDrafts] = useState<Drafts>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [savedGroup, setSavedGroup] = useState<SettingGroup | null>(null);
  const [confirming, setConfirming] = useState(false);

  const settings = useMemo(() => (state.status === 'ready' ? state.data.settings : []), [state]);
  const byGroup = useMemo(() => {
    const map = new Map<SettingGroup, SettingView[]>();
    for (const setting of settings) map.set(setting.group, [...(map.get(setting.group) ?? []), setting]);
    return map;
  }, [settings]);
  const groups = GROUP_ORDER.filter((g) => byGroup.has(g));
  const groupSettings = byGroup.get(group) ?? [];
  const pending = changesFor(groupSettings, drafts);
  const anyPending = changesFor(settings, drafts).length > 0;

  // Leaving the page with unsaved changes: the browser's own "leave site?" prompt.
  useEffect(() => {
    if (!anyPending) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [anyPending]);

  if (state.status === 'loading') {
    return (
      <>
        <PageHeader title={t('settings.title')} />
        <LoadingState lines={8} />
      </>
    );
  }
  if (state.status === 'failed') {
    return (
      <>
        <PageHeader title={t('settings.title')} />
        <ApiFailureState failure={state.failure} onRetry={reload} />
      </>
    );
  }

  const weekStartSetting = settings.find((s) => s.key === 'work.week_start');
  const weekStart = weekStartSetting ? Number(shownValue(weekStartSetting, drafts)) : 7;

  function setDraft(key: string, value: unknown) {
    setSavedGroup(null);
    setDrafts((prev) => ({ ...prev, [key]: { value } }));
  }

  function discard() {
    setDrafts((prev) => {
      const next = { ...prev };
      for (const setting of groupSettings) delete next[setting.key];
      return next;
    });
    setErrors({});
    setFailure(null);
  }

  async function save(changes: SettingChange[]) {
    setConfirming(false);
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
    setData(outcome.data);
    setDrafts((prev) => {
      const next = { ...prev };
      for (const change of changes) delete next[change.key];
      return next;
    });
    setSavedGroup(group);
  }

  function requestSave() {
    if (pending.length === 0) return;
    if (group === 'SECURITY') setConfirming(true);
    else void save(pending);
  }

  return (
    <>
      <PageHeader title={t('settings.title')} />
      {readOnly ? <InlineMessage className="mb-6">{t('settings.readonly')}</InlineMessage> : null}
      <Tabs.Root
        value={group}
        onValueChange={(value) => {
          setGroup(value as SettingGroup);
          setFailure(null);
          setSavedGroup(null);
        }}
        orientation="vertical"
        className="flex flex-col gap-6 lg:flex-row"
      >
        <Tabs.List
          aria-label={t('settings.groups')}
          className="flex gap-1 overflow-x-auto border-b border-border pb-2 lg:w-56 lg:shrink-0 lg:flex-col lg:border-b-0 lg:border-e lg:pe-4 lg:pb-0"
        >
          {groups.map((g) => (
            <Tabs.Trigger key={g} value={g} className={groupTriggerClasses}>
              {t(`settings.group.${g}`)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>

        {groups.map((g) => (
          <Tabs.Content key={g} value={g} className={cn('min-w-0 flex-1 rounded-card', focusRingClasses)}>
            <form
              noValidate
              aria-labelledby={`settings-group-${g}`}
              aria-busy={saving}
              onSubmit={(event) => {
                event.preventDefault();
                requestSave();
              }}
              className="flex flex-col gap-6"
            >
              <h2 id={`settings-group-${g}`} className="text-lg font-semibold">
                {t(`settings.group.${g}`)}
              </h2>
              <div role="status" aria-live="polite">
                {savedGroup === g ? <InlineMessage tone="success">{t('settings.saved')}</InlineMessage> : null}
              </div>
              {(byGroup.get(g) ?? []).map((setting) => (
                <SettingControl
                  key={setting.key}
                  setting={setting}
                  value={shownValue(setting, drafts)}
                  isDefault={shownIsDefault(setting, drafts)}
                  weekStart={weekStart}
                  readOnly={readOnly || saving}
                  errorCode={errors[setting.key]}
                  onChange={(value) => setDraft(setting.key, value)}
                  onRestoreDefault={() => setDraft(setting.key, null)}
                />
              ))}
              {failure && g === group ? <SaveFailureMessage failure={failure} /> : null}
              {!readOnly && g === group && pending.length > 0 ? (
                <div data-sticky-actions className="sticky bottom-0 flex flex-wrap items-center gap-3 border-t border-border bg-background py-4">
                  <p className="text-sm text-muted-foreground">{t('settings.unsaved')}</p>
                  <div className="flex flex-wrap gap-2 ms-auto">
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
          </Tabs.Content>
        ))}
      </Tabs.Root>

      <Dialog open={confirming} onOpenChange={setConfirming}>
        <DialogContent closeLabel={t('common.close')}>
          <DialogTitle>{t('settings.security_confirm.title')}</DialogTitle>
          <DialogDescription>{t('settings.security_confirm.body')}</DialogDescription>
          <DialogFooter>
            {/* The safe choice comes first and gets the initial focus (ux/README: destructive is not the default). */}
            <Button variant="outline" onClick={() => setConfirming(false)} autoFocus>
              {t('common.cancel')}
            </Button>
            <Button onClick={() => void save(pending)}>{t('settings.security_confirm.confirm')}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
