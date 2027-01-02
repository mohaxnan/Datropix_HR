import { BanknoteIcon, CreditCardIcon, FileTextIcon, GlobeIcon, LandmarkIcon, type LucideIcon, ReceiptTextIcon, UserXIcon } from 'lucide-react';
import type { PaymentWay } from './transfersModel';

/**
 * How a block of the payment page looks, as far as no picture of it was compared yet (T-0261 S1). Our guesses are here,
 * and only here, so that they change in one place:
 *  - the icon of each way;
 *  - the entries of the ⋮ menu and their order; a line stands before `track` and before `cancel`;
 *  - the ring and "left to pay": only while a part of the block is paid;
 *  - prepared transfers as rows at the foot of their block;
 *  - people are chosen on a page of their own, not in a side panel.
 */
export const WAY_ICON: Record<PaymentWay, LucideIcon> = {
  WAGE_FILE: FileTextIcon,
  DIRECT: LandmarkIcon,
  PAYROLL_CARD: CreditCardIcon,
  ABROAD: GlobeIcon,
  CASH: BanknoteIcon,
  NO_WAY: UserXIcon,
  CHEQUE: ReceiptTextIcon,
};

export type BlockEntry = 'choose' | 'prepare' | 'bankFile' | 'excel' | 'track' | 'cancel';
export const BLOCK_MENU: readonly BlockEntry[] = ['choose', 'prepare', 'bankFile', 'excel', 'track', 'cancel'];
export const LINE_BEFORE: ReadonlySet<BlockEntry> = new Set(['track', 'cancel']);

/** The ways whose block offers the bank file before a transfer is prepared. */
export const FILE_WAYS: ReadonlySet<PaymentWay> = new Set(['WAGE_FILE', 'DIRECT']);

export const showsRing = (percent: number): boolean => percent > 0 && percent < 100;
