import { CarryDialog, UndoCarryDialog } from './CarryDialogs';
import { RecordPaymentDialog, UndoPaymentDialog } from './PaymentDialogs';
import { RecordReceiptDialog, UndoReceiptDialog } from './ReceiptDialogs';

/** What HR records or takes back; the same names are the keys of their words (`payments.<step>`). */
export type PaymentStep = 'record' | 'undo' | 'receipt' | 'receiptUndo' | 'carry' | 'carryUndo';

export const DIALOGS = {
  record: RecordPaymentDialog,
  undo: UndoPaymentDialog,
  receipt: RecordReceiptDialog,
  receiptUndo: UndoReceiptDialog,
  carry: CarryDialog,
  carryUndo: UndoCarryDialog,
} as const;
