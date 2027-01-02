import { screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { LineFormula } from './formula/LineFormula';
import { OvertimeRow } from './OvertimeExplanation';
import type { PayLine } from './payrollTypes';

// The figures of the card (T-0218): basic 12,000, full wage 16,850, 48 hours over five days, two hours of overtime.
const LINE: PayLine = { code: 'OVERTIME', kind: 'EARNING', amount: 19_042, quantity: 120, unit: 'MINUTES', rate_bp: null };
const BASIS: NonNullable<PayLine['overtime']> = {
  day_rule: 'EIGHT_OR_CONTRACT',
  month_days: 30,
  day_minutes: 480,
  monthly_wage: 1_685_000,
  monthly_basic: 1_200_000,
  hourly_wage: 7_021,
  hourly_basic: 5_000,
  premium_bp: 5000,
  hour_amount: 9_521,
};

function show(line: PayLine, locale: 'ar' | 'en' = 'en') {
  return renderScreen(
    <table>
      <tbody>
        <OvertimeRow line={line} columns={3} />
      </tbody>
    </table>,
    { client: createMockApiClient([]), locale },
  );
}
/** Without the marks that keep a figure left to right. */
const steps = () => screen.getAllByRole('listitem').map((item) => item.textContent?.replace(/[\u2066\u2069]/g, '').replace('\u00a0', ' '));

describe('how an overtime line was calculated', () => {
  it('says it with the figures of the server', async () => {
    show({ ...LINE, overtime: BASIS });
    await screen.findByText('How the overtime was calculated');
    expect(steps()).toEqual([
      'Hour of the full wage: 16,850.00 ÷ 30 days ÷ 8 hours = 70.21',
      'Hour of the basic salary: 12,000.00 ÷ 30 days ÷ 8 hours = 50.00',
      'One overtime hour: 70.21 + 50% of 50.00 = 95.21',
      'Hours 2:00 × 95.21 = 190.42',
    ]);
  });

  it('priced from the base the company chose, and raised to the least of the law (T-0280 S3h)', async () => {
    const sentence = { ar: 'المعادلة', en: 'The formula' };
    const overtime = { ...BASIS, monthly_wage: 1_200_000, hourly_wage: 5_000, hour_amount: 7_500 };
    const own = show({ ...LINE, amount: 15_000, overtime, formula: { sentence, values: [], raised_to: null, lowered_to: null } });
    await screen.findByText('How the overtime was calculated');
    expect(steps()).toHaveLength(4);
    expect(steps()[0]).toBe('Hour worked out by the formula: 12,000.00 ÷ 30 days ÷ 8 hours = 50.00');
    own.unmount();
    const raised: PayLine = { ...LINE, overtime, formula: { sentence, values: [], raised_to: LINE.amount, lowered_to: null } };
    show(raised);
    await screen.findByText('How the overtime was calculated');
    // The amount is not these hours times this hour.
    expect(steps()).toHaveLength(3);
    renderScreen(<LineFormula basis={raised.formula!} code="OVERTIME" />, { client: createMockApiClient([]), locale: 'en' });
    expect(await screen.findByText(/^The formula gave less than the least the law gives for these hours/)).toHaveTextContent('190.42');
  });

  it("the contract's day of 9.6 hours, in Arabic", async () => {
    const overtime = { ...BASIS, day_rule: 'CONTRACT' as const, day_minutes: 576, hourly_wage: 5_851, hourly_basic: 4_167, hour_amount: 7_934 };
    show({ ...LINE, amount: 15_868, overtime }, 'ar');
    expect(await screen.findByText(/ساعات يوم العقد كما هي/)).toBeInTheDocument();
    expect(steps()[0]).toBe('أجر الساعة من كامل الراتب: 16,850.00 ÷ 30 يومًا ÷ 9.6 ساعة = 58.51');
    expect(steps()[3]).toBe('الساعات 2:00 × 79.34 = 158.68');
  });

  it.each([
    [10_000, '100%', 12_021, '120.21'],
    [15_000, '150%', 14_521, '145.21'],
  ])('a policy that pays more than the law (premium %i bp) is said as it is (T-0237)', async (premium, percent, hour, words) => {
    show({ ...LINE, amount: hour * 2, overtime: { ...BASIS, premium_bp: premium, hour_amount: hour } });
    await screen.findByText('How the overtime was calculated');
    expect(steps()[2]).toBe(`One overtime hour: 70.21 + ${percent} of 50.00 = ${words}`);
  });

  it('the hours of his hour rate policy, and raised to what the law gives (T-0285)', async () => {
    const overtime = { ...BASIS, policy_hours: 10 };
    const plain = show({ ...LINE, overtime });
    expect(await screen.findByText(/^Hours of a day by his hour rate policy at the time/)).toHaveTextContent('10');
    expect(screen.queryByText(/the contract's hours/i)).toBeNull();
    expect(steps()).toHaveLength(4);
    plain.unmount();
    show({ ...LINE, amount: 20_000, overtime: { ...overtime, raised_to: 20_000 } });
    await screen.findByText('How the overtime was calculated');
    // The amount is not these hours times this hour, so that step gives way to the one that says why.
    expect(steps()).toHaveLength(4);
    expect(steps()[3]).toBe('Raised to what the law gives for his contract: 200.00');
  });

  it('a payslip without these figures shows nothing', () => {
    show(LINE);
    expect(screen.queryByRole('row')).toBeNull();
  });
});
