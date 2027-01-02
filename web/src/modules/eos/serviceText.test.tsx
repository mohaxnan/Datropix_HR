import { screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { fakeApi, renderScreen } from '@/test/fakeApi';
import { useServiceText } from './eosUi';

function Service({ years, months, days }: { years: number; months: number; days: number }) {
  const text = useServiceText();
  return <p>{text({ years, months, days } as Parameters<typeof text>[0])}</p>;
}
const show = (years: number, months: number, days: number, locale: 'ar' | 'en' = 'ar') => renderScreen(<Service {...{ years, months, days }} />, { client: fakeApi({}).client, locale });

describe('the length of service', () => {
  it.each([
    [7, 7, 24, '7 سنوات، 7 أشهر، 24 يومًا'],
    [1, 2, 1, 'سنة، شهران، يوم'],
    [2, 11, 3, 'سنتان، 11 شهرًا، 3 أيام'],
    [12, 0, 2, '12 سنة، يومان'],
    [0, 0, 0, 'أقل من يوم'],
  ])('%s, %s, %s: counted as Arabic counts', (years, months, days, text) => {
    show(years, months, days);
    expect(screen.getByText(text)).toBeInTheDocument();
  });
  it('in English', () => {
    show(1, 7, 24, 'en');
    expect(screen.getByText('1 year, 7 months, 24 days')).toBeInTheDocument();
  });
});
