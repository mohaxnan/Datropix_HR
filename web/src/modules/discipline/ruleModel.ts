import { toLatinDigits } from '@/lib/digits';
import type { Penalty, ViolationType } from './disciplineTypes';

// The list of the rules (T-0299): found by words or number, counted by category.

/** A rule is found by its number, its code or its words, in either language. */
export function matchesRule(type: ViolationType, search: string): boolean {
  const words = toLatinDigits(search).trim().toLowerCase();
  if (!words) return true;
  return String(type.number ?? '') === words || [type.code, type.name_ar, type.name_en].some((text) => text.toLowerCase().includes(words));
}

export interface CategoryCount {
  category: string;
  on: number;
  total: number;
}

/** The categories that have rules, in the company's order, each with how many of its rules are on. */
export function countCategories(types: readonly ViolationType[], order: readonly string[] = []): CategoryCount[] {
  const counts = new Map<string, CategoryCount>();
  for (const type of types) {
    const count = counts.get(type.category) ?? { category: type.category, on: 0, total: 0 };
    count.total += 1;
    if (type.active) count.on += 1;
    counts.set(type.category, count);
  }
  // One that is not in the list (yet) goes last.
  const at = (category: string) => (order.includes(category) ? order.indexOf(category) : order.length);
  return [...counts.values()].sort((a, b) => at(a.category) - at(b.category));
}

/** The penalty of the nth time (from 0): after the last step it stays the last. */
export const penaltyAt = (type: ViolationType, index: number): Penalty | undefined => type.penalties[index] ?? type.penalties[type.penalties.length - 1];

export const isLawRule = (type: Pick<ViolationType, 'source'>): boolean => type.source === 'LAW';
/** A step the company set itself in a rule of the law. */
export const isOwnStep = (type: ViolationType, index: number): boolean => isLawRule(type) && type.step_sources?.[index] === 'OWN';
/** A rule of the law whose steps are no longer all the law's. */
export const differsFromLaw = (type: ViolationType): boolean =>
  isLawRule(type) && ((type.step_sources ?? []).includes('OWN') || type.penalties.length !== (type.law_penalties ?? []).length);

/** A code out of the English name of a rule: small letters, digits and underscores, starting with a letter. */
export const codeFromName = (name: string): string =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^[^a-z]+/, '')
    .slice(0, 50)
    .replace(/_+$/, '');
