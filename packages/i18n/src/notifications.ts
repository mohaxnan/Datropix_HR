import arNotifications from '../locales/ar/notifications.json' with { type: 'json' };
import enNotifications from '../locales/en/notifications.json' with { type: 'json' };
import type { Locale } from './index.ts';

/**
 * `notifications` namespace (bell dropdown, /notifications, alert settings — T-0130 web). Lazy: see
 * LAZY_NAMESPACES. Counted phrases use i18next plural keys (`_zero/_one/_two/_few/_many/_other` in
 * Arabic, `_one/_other` in English; Intl.PluralRules picks the form).
 */
export const notificationsResources = { ar: arNotifications, en: enNotifications } as const satisfies Record<
  Locale,
  unknown
>;
