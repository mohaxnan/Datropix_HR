import { describe, expect, it } from 'vitest';
import {
  DEFAULT_LOCALE,
  LAZY_NAMESPACES,
  NAMESPACES,
  SUPPORTED_LOCALES,
  directionOf,
  intlLocaleTag,
  isSupportedLocale,
  resources,
} from '../src/index.ts';
import { adminResources } from '../src/admin.ts';
import { attachmentsResources } from '../src/attachments.ts';
import { approvalsResources } from '../src/approvals.ts';
import { custodyResources } from '../src/custody.ts';
import { disciplineResources } from '../src/discipline.ts';
import { lettersResources } from '../src/letters.ts';
import { meResources } from '../src/me.ts';
import { notificationsResources } from '../src/notifications.ts';
import { eosResources } from '../src/eos.ts';
import { leaveResources } from '../src/leave.ts';
import { loansResources } from '../src/loans.ts';
import { payrollResources } from '../src/payroll.ts';
import { peopleResources } from '../src/people.ts';
import { reportsResources } from '../src/reports.ts';
import { rolesResources } from '../src/roles.ts';
import { scheduleResources } from '../src/schedule.ts';
import { sheetResources } from '../src/sheet.ts';
import { companyTasksResources } from '../src/companyTasks.ts';
import { tasksResources } from '../src/tasks.ts';
import { timeResources } from '../src/time.ts';
import { ticketsResources } from '../src/tickets.ts';
import { transfersResources } from '../src/transfers.ts';
import { payrunResources } from '../src/payrun.ts';
import { tripsResources } from '../src/trips.ts';
import { todayResources } from '../src/today.ts';

function flattenKeys(value: unknown, prefix = ''): Map<string, unknown> {
  const out = new Map<string, unknown>();
  if (value && typeof value === 'object') {
    for (const [key, child] of Object.entries(value)) {
      const path = prefix ? `${prefix}.${key}` : key;
      for (const [k, v] of flattenKeys(child, path)) out.set(k, v);
    }
  } else {
    out.set(prefix, value);
  }
  return out;
}

/** The same thing has one name on every page (demo test, 2 January 2027). */
describe('the Arabic word for deductions', () => {
  // The name of the exemption tab and the line above the hour policies stand as in the approved prototype. What a search finds may hold every word.
  const APPROVED = ['الإعفاء من الخصميات', 'وتُحسب خصميات التأخير والخروج المبكر'];
  const words = { adminResources, approvalsResources, custodyResources, disciplineResources, eosResources, loansResources, meResources, notificationsResources, payrollResources, payrunResources, reportsResources, scheduleResources, sheetResources, timeResources, tripsResources };
  it.each(Object.entries(words))('%s', (_, { ar }) => {
    const other = [...flattenKeys(ar)].filter(([key, text]) => !/(^|\.)(syn|menu\.words)\./.test(key) && /[حخ]سميات/.test(String(text)) && !APPROVED.some((kept) => String(text).includes(kept)));
    expect(other).toEqual([]);
  });
});

describe('resources', () => {
  it.each(NAMESPACES)('namespace "%s" has identical keys in ar and en', (ns) => {
    const ar = [...flattenKeys(resources.ar[ns]).keys()].sort();
    const en = [...flattenKeys(resources.en[ns]).keys()].sort();
    expect(ar).toEqual(en);
  });

  // i18next plural suffixes. A counted phrase carries every form its language needs (Intl.PluralRules):
  // Arabic zero/one/two/few/many/other, English one/other. Any other key is the same in both languages.
  const PLURAL_SUFFIX = /_(zero|one|two|few|many|other)$/;
  const PLURAL_FORMS = {
    ar: ['few', 'many', 'one', 'other', 'two', 'zero'],
    en: ['one', 'other'],
  } as const;

  /** Keys with the plural suffix folded into their base, and the forms found per base. */
  function foldPlurals(keys: Iterable<string>) {
    const plain = new Set<string>();
    const forms = new Map<string, string[]>();
    for (const key of keys) {
      const match = PLURAL_SUFFIX.exec(key);
      if (!match) {
        plain.add(key);
        continue;
      }
      const base = key.slice(0, match.index);
      plain.add(base);
      forms.set(base, [...(forms.get(base) ?? []), match[1]!]);
    }
    return { plain, forms };
  }

  const lazy = {
    people: peopleResources,
    approvals: approvalsResources,
    leave: leaveResources,
    time: timeResources,
    today: todayResources,
    transfers: transfersResources,
    trips: tripsResources,
    tickets: ticketsResources,
    payrun: payrunResources,
    admin: adminResources,
    payroll: payrollResources,
    eos: eosResources,
    loans: loansResources,
    custody: custodyResources,
    discipline: disciplineResources,
    letters: lettersResources,
    me: meResources,
    notifications: notificationsResources,
    reports: reportsResources,
    roles: rolesResources,
    schedule: scheduleResources,
    sheet: sheetResources,
    companyTasks: companyTasksResources,
    tasks: tasksResources,
    attachments: attachmentsResources,
  } as const;

  // Product/language names, and pure templates whose words come from other (Arabic) strings.
  // `digits.WESTERN` is the digit sample itself ("0123", ux spec), the same in every language.
  const allowedLatin = new Set([
    // An example of a name in English, in the field for it.
    'payroll:paySettings.items.form.exampleEn.ALLOWANCE',
    'payroll:paySettings.loans.types.nameHint.en',
    'common:nav.maker',
    // The name of a field in quotation marks, in a list.
    'payroll:paySettings.loans.entity.quoted',
    // Where a company task is used: "request type: approval path" (T-0209).
    'companyTasks:used_path',
    // Employee list (T-0243): "name: value", "from – to" and "group (count)" — the words come from other strings.
    'people:list.chips.value',
    'people:list.chips.range',
    'people:list.filter.groupOption',
    'common:app.productName',
    'common:language.en',
    'admin:audit.detail.title',
    'admin:settings.value.digits.WESTERN',
    // Before ← after lines of the settings review / history (spec 08 §6.1): label and values are Arabic.
    'admin:settings.review.line',
    'admin:settings.history_line',
    'reports:chart.row',
    // Tasks (T-0148 W1): a count after a label, and "task: reason" — the words come from other strings.
    'tasks:tab.count',
    // Attendance sheet (T-0149): "value (people)" — both come from other strings.
    'sheet:confirm.ofPeople',
    'tasks:board.column_count',
    'tasks:bulk.failed_line',
    // The attendance sheet (T-0149): templates whose words come from other strings.
    'sheet:chip',
    'sheet:row.date',
    'sheet:act.for',
    // The port number alone (T-0173 S4): the field label says «المنفذ».
    'notifications:email.settings.port_plain',
    // "kind (count)" in the mail log (T-0173 S4): the kind's name comes from another string.
    'notifications:email.log.content_item',
    'sheet:bulk.title',
    // "action: name" and "name: reason" (T-0264 S4): both parts come from other strings.
    'people:invitations.actionFor',
    'people:invitations.leftOut',
  ]);

  it.each(Object.keys(lazy) as Array<keyof typeof lazy>)(
    'lazy namespace "%s" has identical keys in ar and en, non-empty, Arabic in ar',
    (ns) => {
      const ar = flattenKeys(lazy[ns].ar);
      const en = flattenKeys(lazy[ns].en);
      const arFolded = foldPlurals(ar.keys());
      const enFolded = foldPlurals(en.keys());
      expect([...arFolded.plain].sort()).toEqual([...enFolded.plain].sort());
      for (const [locale, folded] of [
        ['ar', arFolded],
        ['en', enFolded],
      ] as const) {
        for (const [base, forms] of folded.forms) {
          expect(forms.sort(), `${locale}:${ns}:${base}`).toEqual([...PLURAL_FORMS[locale]]);
        }
      }
      for (const [key, value] of [...ar, ...en]) {
        expect(typeof value, key).toBe('string');
        expect((value as string).trim(), key).not.toBe('');
      }
      for (const [key, value] of ar) {
        if (allowedLatin.has(`${ns}:${key}`)) continue;
        expect(value as string, `${ns}:${key}`).toMatch(/[؀-ۿ]/);
      }
    },
  );

  it('lists every lazy namespace', () => {
    expect([...LAZY_NAMESPACES].sort()).toEqual(Object.keys(lazy).sort());
  });

  it.each(SUPPORTED_LOCALES)('%s strings are non-empty strings', (locale) => {
    for (const ns of NAMESPACES) {
      for (const [key, value] of flattenKeys(resources[locale][ns])) {
        expect(typeof value, `${locale}:${ns}.${key}`).toBe('string');
        expect((value as string).trim(), `${locale}:${ns}.${key}`).not.toBe('');
      }
    }
  });

  it('Arabic strings actually contain Arabic script (except product/language names)', () => {
    for (const ns of NAMESPACES) {
      for (const [key, value] of flattenKeys(resources.ar[ns])) {
        if (allowedLatin.has(`${ns}:${key}`)) continue;
        expect(value as string, `${ns}:${key}`).toMatch(/[؀-ۿ]/);
      }
    }
  });

  it('keys never contain a dot (i18next reads dots as nesting)', () => {
    for (const ns of NAMESPACES) {
      const walk = (value: unknown) => {
        if (!value || typeof value !== 'object') return;
        for (const [key, child] of Object.entries(value)) {
          expect(key, `${ns}: ${key}`).not.toContain('.');
          walk(child);
        }
      };
      walk(resources.en[ns]);
    }
  });
});

describe('locale helpers', () => {
  it('defaults to Arabic', () => {
    expect(DEFAULT_LOCALE).toBe('ar');
  });

  it('maps direction', () => {
    expect(directionOf('ar')).toBe('rtl');
    expect(directionOf('en')).toBe('ltr');
  });

  it('validates locales', () => {
    expect(isSupportedLocale('ar')).toBe(true);
    expect(isSupportedLocale('en')).toBe(true);
    expect(isSupportedLocale('fr')).toBe(false);
    expect(isSupportedLocale(null)).toBe(false);
  });

  it('pins Western digits by default and formats numbers with them in Arabic', () => {
    expect(intlLocaleTag('ar')).toBe('ar-SA-u-nu-latn');
    expect(new Intl.NumberFormat(intlLocaleTag('ar')).format(1234)).toMatch(/1.?234/);
  });

  it('can switch to Arabic-Indic digits', () => {
    expect(new Intl.NumberFormat(intlLocaleTag('ar', 'arab')).format(5)).toBe('٥');
  });
});
