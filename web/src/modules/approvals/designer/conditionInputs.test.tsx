import { screen } from '@testing-library/react';
import { useState } from 'react';
import { expect, it } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { TYPED_HUNDREDTHS } from '@/test/typedNumbers';
import type { FormField } from '../approvalsTypes';
import { ConditionValueInput } from './conditionInputs';

const field: FormField = { key: 'f1', field_type: 'AMOUNT', label_ar: 'المبلغ', label_en: 'Amount', required: true };

/** As the forms around it: an empty value is an error of the row. */
function Row() {
  const [value, setValue] = useState('');
  return (
    <>
      <ConditionValueInput n={0} field={field} op="gt" value={value} error={value ? undefined : 'Required.'} onChange={setValue} />
      <output>{value}</output>
    </>
  );
}

it('an amount in a condition is read right, or says how to write it', async () => {
  const { user } = renderScreen(<Row />, { client: createMockApiClient([]), locale: 'en' });
  const input = screen.getByRole('textbox');
  expect(screen.getByText('Required.')).toBeInTheDocument();
  for (const [typed, halalas] of TYPED_HUNDREDTHS) {
    await user.clear(input);
    await user.type(input, typed);
    expect(screen.getByRole('status')).toHaveTextContent(halalas === null ? /^$/ : String(halalas));
    expect(screen.queryAllByText(/such as 1,250\.50 or 12\.50/)).toHaveLength(halalas === null ? 1 : 0);
  }
});
