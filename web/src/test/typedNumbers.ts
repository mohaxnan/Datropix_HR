/** What a person may type, and the number it is as plain text; null = refused, never read as another number. */
export const TYPED_NUMBERS: ReadonlyArray<readonly [typed: string, value: string | null]> = [
  ['12,50', null],
  ['1,250', '1250'],
  ['1,2500', null],
  ['12,500.50', '12500.50'],
  [',50', null],
  ['١٢٫٥٠', '12.50'],
  ['١٬٢٥٠', '1250'],
];

/** The same in halalas (or hundredths of a day). */
export const TYPED_HUNDREDTHS = TYPED_NUMBERS.map(([typed, value]) => [typed, value === null ? null : Math.round(Number(value) * 100)] as const);
