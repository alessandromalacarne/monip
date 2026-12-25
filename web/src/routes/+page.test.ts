// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Page from './+page.svelte';
import { api } from '../lib/api';
import type { Dashboard } from '../lib/types';

vi.mock('$app/navigation', () => ({
  goto: vi.fn(async (_path: string) => {}),
  invalidateAll: vi.fn(async () => {}),
}));

vi.mock('../lib/api', () => ({
  ApiError: class ApiError extends Error {
    readonly status: number;
    constructor(status: number, message: string) {
      super(message);
      this.name = 'ApiError';
      this.status = status;
    }
  },
  api: { getDashboard: vi.fn() },
}));

const getDashboard = api.getDashboard as unknown as ReturnType<typeof vi.fn>;

const dashboard: Dashboard = {
  net_worth_cents: 150_00,
  category_totals: [],
  accounts: [
    {
      id: 1,
      name: 'Checking',
      kind: 'wallet',
      parent_account_id: null,
      balance_cents: 100_00,
    },
    {
      id: 2,
      name: 'Emergency fund',
      kind: 'savings',
      parent_account_id: 1,
      balance_cents: 50_00,
    },
    {
      id: 3,
      name: 'Card',
      kind: 'wallet',
      parent_account_id: null,
      balance_cents: -20_00,
    },
    {
      id: 4,
      name: 'Padaria',
      kind: 'external',
      parent_account_id: null,
      balance_cents: 20_00,
    },
  ],
};

beforeEach(() => {
  vi.clearAllMocks();
  getDashboard.mockResolvedValue(dashboard);
});

afterEach(() => cleanup());

describe('dashboard accounts tree', () => {
  it('hides savings until its wallet is expanded, showing the wallet own balance', async () => {
    render(Page);
    expect((await screen.findAllByText('Checking')).length).toBeGreaterThan(0);
    expect(screen.queryByText('Emergency fund')).toBeNull();

    await fireEvent.click(
      screen.getByRole('button', { name: 'Show savings for Checking' }),
    );
    expect(screen.getByText('Emergency fund')).toBeTruthy();
    expect(screen.getByText('R$ 50,00')).toBeTruthy();
  });

  it('offers no expander for a wallet without savings', async () => {
    render(Page);
    await screen.findAllByText('Card');
    expect(
      screen.queryByRole('button', { name: 'Show savings for Card' }),
    ).toBeNull();
  });
});
