// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Page from './+page.svelte';
import { api } from '../../lib/api';
import type { Account } from '../../lib/types';

vi.mock('$app/navigation', () => ({
  goto: vi.fn(async (_path: string) => {}),
  invalidateAll: vi.fn(async () => {}),
}));

vi.mock('../../lib/api', () => ({
  ApiError: class ApiError extends Error {
    readonly status: number;
    constructor(status: number, message: string) {
      super(message);
      this.name = 'ApiError';
      this.status = status;
    }
  },
  api: {
    listAccounts: vi.fn(),
    createAccount: vi.fn(),
    updateAccount: vi.fn(),
    deleteAccount: vi.fn(),
  },
}));

const listAccounts = api.listAccounts as unknown as ReturnType<typeof vi.fn>;

const accounts: Account[] = [
  { id: 1, name: 'Checking', kind: 'wallet', parent_account_id: null },
  {
    id: 2,
    name: 'Emergency fund',
    kind: 'savings',
    parent_account_id: 1,
  },
  { id: 3, name: 'Card', kind: 'wallet', parent_account_id: null },
  { id: 4, name: 'Padaria', kind: 'external', parent_account_id: null },
];

beforeEach(() => {
  vi.clearAllMocks();
  listAccounts.mockResolvedValue(accounts);
});

afterEach(() => cleanup());

describe('accounts savings tree', () => {
  it('hides savings until its wallet is expanded, then shows it with actions', async () => {
    render(Page);
    expect(await screen.findByText('Checking')).toBeTruthy();
    expect(screen.queryByText('Emergency fund')).toBeNull();

    await fireEvent.click(
      screen.getByRole('button', { name: 'Show savings for Checking' }),
    );
    expect(screen.getByText('Emergency fund')).toBeTruthy();
    expect(screen.getAllByRole('button', { name: 'Edit' })).toHaveLength(4);
  });

  it('offers no expander for a wallet without savings', async () => {
    render(Page);
    await screen.findByText('Card');
    expect(
      screen.queryByRole('button', { name: 'Show savings for Card' }),
    ).toBeNull();
  });
});
