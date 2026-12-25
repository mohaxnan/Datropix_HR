import { describe, expect, it } from 'vitest';
import type { ChartLevel, ChartNode } from './chartApi';
import { TOP, appendPage, levelsToRefresh, loadingLevel, readChartPerson, readyLevel } from './chartModel';

const node = (id: string): ChartNode => ({
  employee: { id, employee_code: id, full_name_ar: id, full_name_en: id },
  direct_reports: 0,
  org_unit: null,
  position: null,
  top_of_company: false,
});

const page = (ids: string[], next: string | null, limited = false): ChartLevel => ({
  items: ids.map(node),
  limited,
  page: { has_more: next !== null, next_cursor: next },
});

describe('chart model', () => {
  it('reads the person to start from, or none', () => {
    expect(readChartPerson('?person=abc')).toBe('abc');
    expect(readChartPerson('?person=')).toBeNull();
    expect(readChartPerson('')).toBeNull();
  });

  it('adds the next page under the first, once per person, and keeps where to go on', () => {
    const first = readyLevel(page(['a', 'b'], '2'));
    expect(first.next).toBe('2');
    const both = appendPage({ ...first, loadingMore: true }, page(['b', 'c'], null, true));
    expect(both.items.map((n) => n.employee.id)).toEqual(['a', 'b', 'c']);
    expect(both.next).toBeNull();
    expect(both.limited).toBe(true);
    expect(both.loadingMore).toBe(false);
  });

  it('reads again the top and the open levels only', () => {
    const levels = new Map([
      [TOP, loadingLevel()],
      ['a', loadingLevel()],
      ['b', loadingLevel()],
    ]);
    expect(levelsToRefresh(levels, new Set(['b']))).toEqual([TOP, 'b']);
  });
});
