export type AccountKind = 'wallet' | 'external' | 'equity';

export interface Account {
  id: number;
  name: string;
  kind: AccountKind;
}

export interface Category {
  id: number;
  name: string;
}

export interface AccountPayload {
  name: string;
  kind: AccountKind;
}

export interface CategoryPayload {
  name: string;
}

export interface Leg {
  id: number;
  transaction_id: number;
  account_id: number;
  amount_cents: number;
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
}

export interface NewTransaction {
  date: string;
  description: string;
  category_id?: number | null;
  legs: NewLeg[];
}

export interface AccountWithBalance {
  id: number;
  name: string;
  kind: AccountKind;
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
