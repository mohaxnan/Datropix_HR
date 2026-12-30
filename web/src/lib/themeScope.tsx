import { createContext, useContext } from 'react';

/** Sections with a look of their own. The values are in @datropix/design-tokens (`payrollScope`). */
export type ThemeScope = 'payroll';

const ScopeContext = createContext<ThemeScope | undefined>(undefined);

/** Set once, by the app shell, around the page; the element around the page carries `data-theme-scope` as well. */
export const ThemeScopeProvider = ScopeContext.Provider;

/** The scope this part is shown in. Dialogs and menus open outside the page, so they ask here and carry it themselves. */
export const useThemeScope = () => useContext(ScopeContext);

/** The settings home and the payroll settings (T-0280): the pay groups and the payroll sections. The other settings pages are not among them. */
export const isPaySettingsPath = (path: string): boolean =>
  /^\/(payroll\/(pay-groups|calculation-settings)|admin\/settings\/(payroll|pay-components|eos))(\/|$)|^\/admin\/settings\/?$/.test(path);

/** The new look was agreed for payroll only (Owner, 2026-12-29): every page under `/payroll`, the settings home and the payroll settings, nothing else. */
export const themeScopeOf = (path: string): ThemeScope | undefined => (/^\/payroll(\/|$)/.test(path) || isPaySettingsPath(path) ? 'payroll' : undefined);
