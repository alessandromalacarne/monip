import { loadToken } from './token';
import type {
  Account,
  AccountPayload,
  Category,
  CategoryPayload,
  Dashboard,
  Features,
  NewTransaction,
  OpeningBalancePayload,
  OpeningBalanceReport,
  PluggyAccount,
  PluggyCredentials,
  SyncPayload,
  SyncReport,
  Transaction,
} from './types';

export class ApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers);
  const token = loadToken();
  if (token) {
    headers.set('Authorization', `Bearer ${token}`);
  }
  if (init.body) {
    headers.set('Content-Type', 'application/json');
  }

  const response = await fetch(path, { ...init, headers });
  if (!response.ok) {
    const body: unknown = await response.json().catch(() => null);
    const message =
      body !== null &&
      typeof body === 'object' &&
      'error' in body &&
      typeof body.error === 'string'
        ? body.error
        : `request failed (${response.status})`;
    throw new ApiError(response.status, message);
  }
  if (response.status === 204) {
    return undefined as T;
  }
  return (await response.json()) as T;
}

export const api = {
  listAccounts(): Promise<Account[]> {
    return request<Account[]>('/api/accounts');
  },
  createAccount(payload: AccountPayload): Promise<Account> {
    return request<Account>('/api/accounts', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateAccount(id: number, payload: AccountPayload): Promise<Account> {
    return request<Account>(`/api/accounts/${id}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
  },
  deleteAccount(id: number): Promise<void> {
    return request<void>(`/api/accounts/${id}`, { method: 'DELETE' });
  },
  listCategories(): Promise<Category[]> {
    return request<Category[]>('/api/categories');
  },
  createCategory(payload: CategoryPayload): Promise<Category> {
    return request<Category>('/api/categories', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  updateCategory(id: number, payload: CategoryPayload): Promise<Category> {
    return request<Category>(`/api/categories/${id}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    });
  },
  deleteCategory(id: number): Promise<void> {
    return request<void>(`/api/categories/${id}`, { method: 'DELETE' });
  },
  listTransactions(): Promise<Transaction[]> {
    return request<Transaction[]>('/api/transactions');
  },
  createTransaction(transaction: NewTransaction): Promise<Transaction> {
    return request<Transaction>('/api/transactions', {
      method: 'POST',
      body: JSON.stringify(transaction),
    });
  },
  updateTransaction(
    id: number,
    transaction: NewTransaction,
  ): Promise<Transaction> {
    return request<Transaction>(`/api/transactions/${id}`, {
      method: 'PUT',
      body: JSON.stringify(transaction),
    });
  },
  deleteTransaction(id: number): Promise<void> {
    return request<void>(`/api/transactions/${id}`, { method: 'DELETE' });
  },
  getDashboard(from?: string, to?: string): Promise<Dashboard> {
    const params = new URLSearchParams();
    if (from) params.set('from', from);
    if (to) params.set('to', to);
    const query = params.toString();
    return request<Dashboard>(`/api/dashboard${query ? `?${query}` : ''}`);
  },
  getFeatures(): Promise<Features> {
    return request<Features>('/api/features');
  },
  listPluggyAccounts(credentials: PluggyCredentials): Promise<PluggyAccount[]> {
    return request<PluggyAccount[]>('/api/pluggy/accounts', {
      method: 'POST',
      body: JSON.stringify({ credentials }),
    });
  },
  syncPluggy(payload: SyncPayload): Promise<SyncReport> {
    return request<SyncReport>('/api/pluggy/sync', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
  postPluggyOpeningBalance(
    payload: OpeningBalancePayload,
  ): Promise<OpeningBalanceReport> {
    return request<OpeningBalanceReport>('/api/pluggy/opening-balance', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },
};
