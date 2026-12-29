// Where the payroll settings lead back to: the last page of the app that is not one of them (T-0280 S1).
// Kept for this visit only; after a reload the menu has its own fallback.
let place: string | null = null;

export function rememberPlace(address: string): void {
  place = address;
}

export const lastPlace = (): string | null => place;
