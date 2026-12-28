export type AccountKind = 'wallet' | 'savings' | 'external' | 'equity';

export interface Account {
  id: number;
  name: string;
  kind: AccountKind;
  /** Wallet a savings account lives inside; null for other kinds. */
  parent_account_id: number | null;
}

export interface Category {
  id: number;
  name: string;
}

export interface AccountPayload {
  name: string;
  kind: AccountKind;
  parent_account_id?: number | null;
}

export interface CategoryPayload {
  name: string;
}

export type PaymentMethodKind = 'pix' | 'credit_card' | 'debit_card' | 'cash';

export interface PaymentMethod {
  id: number;
  account_id: number;
  kind: PaymentMethodKind;
  /** Stored identifier: masked Pix chave, card last 4 digits, or null for cash. */
  identifier: string | null;
  is_virtual: boolean;
}

export interface PaymentMethodPayload {
  account_id: number;
  kind: PaymentMethodKind;
  /** Raw input: full Pix chave (masked by the server before storage) or card last 4 digits. */
  identifier?: string | null;
  is_virtual?: boolean;
}

export interface Leg {
  id: number;
  transaction_id: number;
  account_id: number;
  amount_cents: number;
  payment_method_id: number | null;
}

export interface Transaction {
  id: number;
  date: string;
  description: string;
  category_id: number | null;
  legs: Leg[];
}

export interface NewLeg {
  account_id: number;
  amount_cents: number;
  payment_method_id?: number | null;
}

export interface NewTransaction {
  date: string;
  description: string;
  category_id?: number | null;
  legs: NewLeg[];
}

export interface AccountWithBalance extends Account {
  balance_cents: number;
}

export interface CategoryTotal {
  category: Category;
  amount_cents: number;
}

export interface Dashboard {
  accounts: AccountWithBalance[];
  category_totals: CategoryTotal[];
  net_worth_cents: number;
}

export interface PluggyAccount {
  id: string;
  type: string;
  subtype: string | null;
  name: string;
  currencyCode: string | null;
  balance: number | null;
}

export interface PluggyCredentials {
  client_id: string;
  client_secret: string;
  item_id: string;
}

export interface Features {
  pluggy: boolean;
}

export interface SyncPayload {
  credentials: PluggyCredentials;
  wallet_account_id: number;
  pluggy_account_id: string;
  date_from?: string;
  date_to?: string;
}

export interface NameCollision {
  name: string;
  account_id: number;
  kind: AccountKind;
}

export type SkippedReason =
  | 'pending'
  | 'unknown_status'
  | 'unsupported_amount'
  | 'invalid_date'
  | 'no_counterparty'
  | 'name_collision'
  | 'sign_mismatch';

export interface SkippedTransaction {
  pluggy_id: string;
  provider_id: string | null;
  date: string;
  description: string;
  amount_cents: number | null;
  currency_code: string | null;
  status: string | null;
  reason: SkippedReason;
  counterparty: string | null;
}

export interface SyncReport {
  created: number;
  duplicates: number;
  skipped_pending: number;
  skipped_no_counterparty: number;
  skipped_unsupported: number;
  skipped_name_collision: number;
  name_collisions: NameCollision[];
  skipped: SkippedTransaction[];
  /** Pluggy's reported balance at sync start; null when not reported. */
  pluggy_balance_cents: number | null;
  /** Monip wallet balance after this import. */
  wallet_balance_cents: number;
  /** pluggy_balance_cents - wallet_balance_cents; null when unknown. */
  implied_opening_cents: number | null;
}

export interface OpeningBalancePayload {
  wallet_account_id: number;
  pluggy_account_id: string;
  amount_cents: number;
}

export interface OpeningBalanceReport {
  already_posted: boolean;
  transaction: Transaction;
}
