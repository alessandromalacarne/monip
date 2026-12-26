import type { NewTransaction } from './types';

interface TransferParams {
  date: string;
  description: string;
  toName: string | undefined;
  categoryId: number | '';
  fromId: number;
  toId: number;
  amountCents: number;
  fallbackDescription: string;
}

/**
 * The `NewTransaction` both transfer forms submit: the typed description,
 * falling back to the destination account's name, then to the caller's
 * default; the amount leaves `fromId` and lands on `toId`.
 */
export function buildTransferTransaction({
  date,
  description,
  toName,
  categoryId,
  fromId,
  toId,
  amountCents,
  fallbackDescription,
}: TransferParams): NewTransaction {
  return {
    date,
    description: description.trim() || toName || fallbackDescription,
    category_id: categoryId === '' ? null : categoryId,
    legs: [
      { account_id: fromId, amount_cents: -amountCents },
      { account_id: toId, amount_cents: amountCents },
    ],
  };
}
