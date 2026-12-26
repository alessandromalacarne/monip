import type { Account } from './types';

/** Savings buckets grouped by the id of the wallet they live inside. */
export function groupSavingsByParent<
  T extends Pick<Account, 'kind' | 'parent_account_id'>,
>(accounts: readonly T[]): Map<number, T[]> {
  const grouped = new Map<number, T[]>();
  for (const account of accounts) {
    if (account.kind === 'savings' && account.parent_account_id !== null) {
      const siblings = grouped.get(account.parent_account_id) ?? [];
      siblings.push(account);
      grouped.set(account.parent_account_id, siblings);
    }
  }
  return grouped;
}

/** Toggle one wallet in an expanded-wallets set. */
export function toggleExpandedWallet(expanded: Set<number>, id: number): void {
  if (expanded.has(id)) {
    expanded.delete(id);
  } else {
    expanded.add(id);
  }
}
