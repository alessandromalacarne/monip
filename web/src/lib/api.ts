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
  PaymentMethod,
  PaymentMethodPayload,
  PluggyAccount,
  PluggyCredentials,
  SyncPayload,
  SyncReport,
  Transaction,
} from './types';

declare global {
  interface Window {
    /**
     * API origin override, set before the app loads (e.g. by a desktop
     * shell pointing at a server on another origin). Unset or empty
     * means same-origin relative paths.
     */
    __MONIP_API_BASE__?: string;
  }
}

function apiBase(): string {
  if (typeof window === 'undefined') {
    return '';
  }
  return (window.__MONIP_API_BASE__ ?? '').replace(/\/+$/, '');
}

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

  const response = await fetch(`${apiBase()}${path}`, { ...init, headers });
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

function post<T>(path: string, payload: unknown): Promise<T> {
  return request<T>(path, { method: 'POST', body: JSON.stringify(payload) });
}

function put<T>(path: string, payload: unknown): Promise<T> {
  return request<T>(path, { method: 'PUT', body: JSON.stringify(payload) });
}

function del(path: string): Promise<void> {
  return request<void>(path, { method: 'DELETE' });
}

export const api = {
  listAccounts(): Promise<Account[]> {
    return request<Account[]>('/api/accounts');
  },
  createAccount(payload: AccountPayload): Promise<Account> {
    return post<Account>('/api/accounts', payload);
  },
  updateAccount(id: number, payload: AccountPayload): Promise<Account> {
    return put<Account>(`/api/accounts/${id}`, payload);
  },
  deleteAccount(id: number): Promise<void> {
    return del(`/api/accounts/${id}`);
  },
  listCategories(): Promise<Category[]> {
    return request<Category[]>('/api/categories');
  },
  createCategory(payload: CategoryPayload): Promise<Category> {
    return post<Category>('/api/categories', payload);
  },
  updateCategory(id: number, payload: CategoryPayload): Promise<Category> {
    return put<Category>(`/api/categories/${id}`, payload);
  },
  deleteCategory(id: number): Promise<void> {
    return del(`/api/categories/${id}`);
  },
  listPaymentMethods(): Promise<PaymentMethod[]> {
    return request<PaymentMethod[]>('/api/payment-methods');
  },
  createPaymentMethod(payload: PaymentMethodPayload): Promise<PaymentMethod> {
    return post<PaymentMethod>('/api/payment-methods', payload);
  },
  updatePaymentMethod(
    id: number,
    payload: PaymentMethodPayload,
  ): Promise<PaymentMethod> {
    return put<PaymentMethod>(`/api/payment-methods/${id}`, payload);
  },
  deletePaymentMethod(id: number): Promise<void> {
    return del(`/api/payment-methods/${id}`);
  },
  listTransactions(): Promise<Transaction[]> {
    return request<Transaction[]>('/api/transactions');
  },
  createTransaction(transaction: NewTransaction): Promise<Transaction> {
    return post<Transaction>('/api/transactions', transaction);
  },
  updateTransaction(
    id: number,
    transaction: NewTransaction,
  ): Promise<Transaction> {
    return put<Transaction>(`/api/transactions/${id}`, transaction);
  },
  deleteTransaction(id: number): Promise<void> {
    return del(`/api/transactions/${id}`);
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
    return post<PluggyAccount[]>('/api/pluggy/accounts', { credentials });
  },
  syncPluggy(payload: SyncPayload): Promise<SyncReport> {
    return post<SyncReport>('/api/pluggy/sync', payload);
  },
  postPluggyOpeningBalance(
    payload: OpeningBalancePayload,
  ): Promise<OpeningBalanceReport> {
    return post<OpeningBalanceReport>('/api/pluggy/opening-balance', payload);
  },
};
