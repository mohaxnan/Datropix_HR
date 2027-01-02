import { createContext, useContext } from 'react';

/** Sections with a look of their own. The values are in @datropix/design-tokens (`payrollScope`). */
export type ThemeScope = 'payroll';

const ScopeContext = createContext<ThemeScope | undefined>(undefined);

/** Set once, by the app shell, around the page; the element around the page carries `data-theme-scope` as well. */
export const ThemeScopeProvider = ScopeContext.Provider;

/** The scope this part is shown in. Dialogs and menus open outside the page, so they ask here and carry it themselves. */
export const useThemeScope = () => useContext(ScopeContext);

/** How switches and dropdowns look: `settings` is the look of the approved payroll settings; nothing = that of every other page. */
export type ControlLook = 'settings';

const LookContext = createContext<ControlLook | undefined>(undefined);

/** Set once, by the app shell, around a page of the payroll settings. A context, so that dialogs and drawers have it too. */
export const ControlLookProvider = LookContext.Provider;
export const useControlLook = () => useContext(LookContext);

/** The settings home and the payroll settings (T-0280): the pay groups and the payroll sections. They have the look of payroll. */
export const isPaySettingsPath = (path: string): boolean =>
  /^\/(payroll\/(pay-groups|calculation-settings)|admin\/settings\/(payroll|pay-components|eos|social-insurance))(\/|$)|^\/admin\/settings\/?$/.test(path);

/**
 * Every page of the settings: it has the settings menu in the place of the side nav. Beside `/admin/…` these are the lists of
 * the company that only the settings lead to; the org chart, the positions and the custody items belong to the daily work.
 */
export const isSettingsPath = (path: string): boolean =>
  isPaySettingsPath(path) ||
  /^\/(admin|people\/(work-locations|business-units|grades|areas|fields|prehire-form|groups)|discipline\/table|tasks\/(company|rules|exit-plans)|custody\/types)(\/|$)/.test(path);

/** The new look was agreed for payroll only (Owner, 2026-12-29): every page under `/payroll`, the settings home and the payroll settings, nothing else. */
export const themeScopeOf = (path: string): ThemeScope | undefined => (/^\/payroll(\/|$)/.test(path) || isPaySettingsPath(path) ? 'payroll' : undefined);
