/** A synthetic Saudi IBAN with correct check digits (bank 80, made-up account) — tests and demos only. */
export function syntheticIban(account = '000000608010167519'): string {
  const bban = `80${account}`;
  const numeric = `${bban}SA00`.replace(/[A-Z]/g, (c) => String(c.charCodeAt(0) - 55));
  let remainder = 0;
  for (const digit of numeric) remainder = (remainder * 10 + Number(digit)) % 97;
  return `SA${String(98 - remainder).padStart(2, '0')}${bban}`;
}
