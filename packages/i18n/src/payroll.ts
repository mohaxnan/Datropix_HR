import arPayroll from '../locales/ar/payroll.json' with { type: 'json' };
import enPayroll from '../locales/en/payroll.json' with { type: 'json' };
import type { Locale } from './index.ts';

/** `payroll` namespace (pay components, runs, run detail, entries, payslip, WPS file — T-0121 web). Lazy: see LAZY_NAMESPACES. */
export const payrollResources = { ar: arPayroll, en: enPayroll } as const satisfies Record<Locale, unknown>;
