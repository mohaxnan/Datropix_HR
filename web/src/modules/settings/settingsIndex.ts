import type { ApiClient } from '@datropix/api-client';
import { useMemo } from 'react';
import { type ClientResult, type LoadState, useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { i18nKeyOf } from './settingsModel';
import { type SearchEntry, type SearchIndex, buildIndex } from './settingsSearch';
import { type HubSection, SECTIONS, type SectionDef, hrefOfKey, sectionDef, sectionOfGroup } from './settingsSections';

// What the settings search knows, for the settings home and for the settings menu.

export type Visible = { def: SectionDef; hub: Omit<HubSection, 'section'> };

/** The status of a card the server's hub does not list: nothing to count, and its holder may change it. */
const NO_STATUS: Visible['hub'] = { can_change: true, changed_count: null, last_changed_at: null, last_changed_by: null, list_count: null };

type Hub = { sections: HubSection[] };

/** The sections this reader may open, in the order of the screen; none until they are read. */
export function useVisibleSections(state: LoadState<Hub>): Visible[] {
  const { can } = usePermissions();
  return useMemo(() => {
    if (state.status !== 'ready') return [];
    const sections = Array.isArray(state.data.sections) ? state.data.sections : [];
    const listed: Visible[] = sections.flatMap((section) => {
      const def = sectionDef(section.section);
      return def ? [{ def, hub: section }] : [];
    });
    const others = SECTIONS.filter((def) => def.needs && can(def.needs)).map((def) => ({ def, hub: NO_STATUS }));
    return [...listed, ...others].sort((a, b) => SECTIONS.indexOf(a.def) - SECTIONS.indexOf(b.def));
  }, [state, can]);
}

/** The single settings, for the search only: a failure or `ask: false` leaves them out. */
export function useSettingKeys(client: ApiClient, ask = true) {
  const { state } = useApiLoad(
    async (): Promise<ClientResult<{ settings: ReadonlyArray<{ key: string; group: Parameters<typeof sectionOfGroup>[0] }> }>> =>
      ask ? client.GET('/v1/tenancy/settings') : { data: { settings: [] }, response: new Response() },
    [client, ask],
  );
  return useMemo(() => (state.status === 'ready' && Array.isArray(state.data.settings) ? state.data.settings : []), [state]);
}

/** Every section, list and setting this reader may open, with the words it is found by. */
export function useSettingsIndex(visible: readonly Visible[], settingKeys: ReturnType<typeof useSettingKeys>): SearchIndex {
  const { t } = useAdminTranslation();
  const { can } = usePermissions();
  return useMemo(() => {
    const entries: SearchEntry[] = [];
    const shown = new Set(visible.map(({ def }) => def.section));
    for (const { def } of visible) {
      const name = t(`hub.section.${def.section}`);
      entries.push({
        id: `section:${def.section}`,
        kind: 'section',
        label: name,
        breadcrumb: t(`hub.cluster.${def.cluster}`),
        href: def.href,
        words: `${t(`hub.syn.${def.section}`, { defaultValue: '' })} ${t(`hub.desc.${def.section}`)}`,
      });
      for (const link of def.links) {
        if (link.href === def.href || (link.needs && !can(link.needs))) continue;
        entries.push({
          id: `link:${def.section}:${link.id}`,
          kind: 'section',
          label: t(`hub.link.${link.id}`),
          breadcrumb: name,
          href: link.href,
          words: t(`hub.syn.${link.id}`, { defaultValue: '' }),
        });
      }
    }
    for (const { key, group } of settingKeys) {
      const def = sectionOfGroup(group);
      if (!def || !shown.has(def.section)) continue;
      const known = i18nKeyOf(key);
      entries.push({
        id: `key:${key}`,
        kind: 'setting',
        label: t(`settings.key.${known}.label`, { defaultValue: key }),
        breadcrumb: `${t(`hub.section.${def.section}`)} › ${t(`settings.group.${group}`, { defaultValue: group })}`,
        href: hrefOfKey(def, key),
        words: `${t(`hub.key_syn.${known}`, { defaultValue: '' })} ${t(`settings.key.${known}.desc`, { defaultValue: '' })} ${key}`,
      });
    }
    return buildIndex(entries);
  }, [visible, settingKeys, t, can]);
}
