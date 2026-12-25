// @vitest-environment happy-dom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Page from './+page.svelte';
import { api, ApiError } from '../../lib/api';

const navigation = vi.hoisted(() => ({
  goto: vi.fn(async (_path: string) => {}),
  invalidateAll: vi.fn(async () => {}),
}));

vi.mock('$app/navigation', () => navigation);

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
    listCategories: vi.fn(),
    createTransaction: vi.fn(),
  },
}));

const listAccounts = api.listAccounts as unknown as ReturnType<typeof vi.fn>;
const listCategories = api.listCategories as unknown as ReturnType<
  typeof vi.fn
>;
const createTransaction = api.createTransaction as unknown as ReturnType<
  typeof vi.fn
>;

const twoAccounts = [
  { id: 1, name: 'Wallet', kind: 'wallet', parent_account_id: null },
  { id: 2, name: 'Padaria', kind: 'external', parent_account_id: null },
];

beforeEach(() => {
  vi.clearAllMocks();
  listCategories.mockResolvedValue([]);
  window.localStorage.setItem('monip:token', 'secret');
});

afterEach(() => cleanup());

describe('operation +page loading', () => {
  it('asks for at least two accounts when fewer are loaded', async () => {
    listAccounts.mockResolvedValue([twoAccounts[0]]);
    render(Page);
    await waitFor(() => {
      expect(screen.getByText(/Add at least two accounts/)).toBeTruthy();
    });
  });

  it('shows the load error when listing accounts fails', async () => {
    listAccounts.mockRejectedValue(new Error('backend down'));
    render(Page);
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('backend down');
    });
  });

  it('clears the token and goes to login when loading returns 401', async () => {
    listAccounts.mockRejectedValue(new ApiError(401, 'unauthorized'));
    render(Page);
    await waitFor(() => {
      expect(navigation.goto).toHaveBeenCalledWith('/login');
    });
    expect(window.localStorage.getItem('monip:token')).toBeNull();
    expect(navigation.invalidateAll).toHaveBeenCalled();
  });
});

describe('operation +page saving', () => {
  it('renders the operation screen and saves through createTransaction', async () => {
    listAccounts.mockResolvedValue(twoAccounts);
    createTransaction.mockResolvedValue({});
    render(Page);

    const input = await screen.findByRole('textbox', { name: 'Amount' });
    await fireEvent.input(input, { target: { value: '1250' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    await fireEvent.click(screen.getByRole('button', { name: /Wallet/ }));
    await fireEvent.click(screen.getByRole('button', { name: /Padaria/ }));
    await fireEvent.click(
      screen.getByRole('button', { name: 'Confirm operation' }),
    );

    await waitFor(() => {
      expect(createTransaction).toHaveBeenCalledTimes(1);
    });
    const payload = createTransaction.mock.calls[0]![0];
    expect(payload.legs).toEqual([
      { account_id: 1, amount_cents: -1250 },
      { account_id: 2, amount_cents: 1250 },
    ]);
    expect(screen.getByRole('heading', { name: 'Approved' })).toBeTruthy();
  });

  it('clears the token and goes to login when saving returns 401', async () => {
    listAccounts.mockResolvedValue(twoAccounts);
    createTransaction.mockRejectedValue(new ApiError(401, 'unauthorized'));
    render(Page);

    const input = await screen.findByRole('textbox', { name: 'Amount' });
    await fireEvent.input(input, { target: { value: '100' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    await fireEvent.click(screen.getByRole('button', { name: /Wallet/ }));
    await fireEvent.click(screen.getByRole('button', { name: /Padaria/ }));
    await fireEvent.click(
      screen.getByRole('button', { name: 'Confirm operation' }),
    );

    await waitFor(() => {
      expect(navigation.goto).toHaveBeenCalledWith('/login');
    });
    expect(window.localStorage.getItem('monip:token')).toBeNull();
    // Let the pending confirm/render microtasks settle before asserting:
    // the redirect resolving is what resolves the save, so the screen's
    // reaction to it is still in flight when the waitFor above returns.
    await new Promise((resolve) => setTimeout(resolve, 0));
    // The transfer was not saved, so the screen must not claim approval.
    // (In a real browser the redirect unmounts it before this matters.)
    expect(screen.queryByRole('heading', { name: 'Approved' })).toBeNull();
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();
  });
});
