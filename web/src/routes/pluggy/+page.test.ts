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
    listPluggyAccounts: vi.fn(),
    syncPluggy: vi.fn(),
    postPluggyOpeningBalance: vi.fn(),
    getFeatures: vi.fn(),
  },
}));

const listAccounts = api.listAccounts as unknown as ReturnType<typeof vi.fn>;
const listPluggyAccounts = api.listPluggyAccounts as unknown as ReturnType<
  typeof vi.fn
>;
const syncPluggy = api.syncPluggy as unknown as ReturnType<typeof vi.fn>;
const postPluggyOpeningBalance =
  api.postPluggyOpeningBalance as unknown as ReturnType<typeof vi.fn>;
const getFeatures = api.getFeatures as unknown as ReturnType<typeof vi.fn>;

const storedCredentials = {
  client_id: 'cid',
  client_secret: 's3cr3t',
  item_id: 'item-1',
};

const walletAccounts = [
  { id: 1, name: 'Wallet', kind: 'wallet', parent_account_id: null },
  { id: 2, name: 'Padaria', kind: 'external', parent_account_id: null },
  { id: 3, name: 'Savings', kind: 'wallet', parent_account_id: null },
];

const pluggyAccounts = [
  {
    id: 'pluggy-bank-1',
    type: 'BANK',
    subtype: 'CHECKING_ACCOUNT',
    name: 'Mercado Pago',
    currencyCode: 'BRL',
    balance: 200,
  },
  {
    id: 'pluggy-credit-1',
    type: 'CREDIT',
    subtype: 'CREDIT_CARD',
    name: 'Credit card',
    currencyCode: 'BRL',
    balance: null,
  },
];

const emptyReport = {
  created: 0,
  duplicates: 0,
  skipped_pending: 0,
  skipped_no_counterparty: 0,
  skipped_unsupported: 0,
  skipped_name_collision: 0,
  name_collisions: [],
  skipped: [],
  pluggy_balance_cents: null,
  wallet_balance_cents: 0,
  implied_opening_cents: null,
};

// happy-dom's :checked does not match a selected <option>, and Svelte's
// select binding looks the value up via querySelector(':checked').
// Shim just that query so the binding sees the chosen option.
async function selectOption(select: HTMLSelectElement, value: string) {
  const originalQuerySelector = select.querySelector.bind(select);
  select.querySelector = ((selector: string) =>
    selector === ':checked'
      ? select.options[select.selectedIndex]
      : originalQuerySelector(selector)) as typeof select.querySelector;
  select.value = value;
  select.dispatchEvent(new window.Event('change', { bubbles: true }));
}

async function readyPage() {
  render(Page);
  return screen.findByRole('button', { name: 'Sync transactions' });
}

// A sync report with created/duplicated rows, one name collision, and one
// skipped row per reason the page renders individually.
const reportWithSkipped = {
  ...emptyReport,
  created: 2,
  duplicates: 1,
  skipped_pending: 1,
  skipped_no_counterparty: 1,
  name_collisions: [
    {
      name: 'Loja do Ze',
      account_id: 1,
      kind: 'wallet',
      parent_account_id: null,
    },
  ],
  skipped: [
    {
      pluggy_id: 'tx-pending',
      provider_id: 'prov-pending',
      date: '2026-01-10T15:00:00.000Z',
      description: 'Scheduled payment',
      amount_cents: -1000,
      currency_code: 'BRL',
      status: 'PENDING',
      reason: 'pending',
      counterparty: 'Landlord',
    },
    {
      pluggy_id: 'tx-4',
      provider_id: 'prov-4',
      date: '2026-01-10T15:00:00.000Z',
      description: 'Sem contraparte',
      amount_cents: -500,
      currency_code: 'BRL',
      status: 'POSTED',
      reason: 'no_counterparty',
      counterparty: null,
    },
  ],
};

// Loads the page, picks the BANK Pluggy account and the given Monip
// wallet, and waits until the sync button is enabled.
async function pickBankAndWallet(walletValue: string) {
  const submit = await readyPage();
  await selectOption(
    screen.getByLabelText(/Pluggy account/) as HTMLSelectElement,
    'pluggy-bank-1',
  );
  await selectOption(
    screen.getByLabelText(/Monip wallet/) as HTMLSelectElement,
    walletValue,
  );
  await waitFor(() => {
    expect((submit as HTMLButtonElement).disabled).toBe(false);
  });
  return submit;
}

async function fillCredentialForm(
  clientId: string,
  clientSecret: string,
  itemId: string,
) {
  await fireEvent.input(screen.getByLabelText(/Client ID/), {
    target: { value: clientId },
  });
  await fireEvent.input(screen.getByLabelText(/Client secret/), {
    target: { value: clientSecret },
  });
  await fireEvent.input(screen.getByLabelText(/Item ID/), {
    target: { value: itemId },
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  window.localStorage.setItem('monip:token', 'secret');
  window.localStorage.setItem(
    'monip:pluggy-credentials',
    JSON.stringify(storedCredentials),
  );
  getFeatures.mockResolvedValue({ pluggy: true });
  listAccounts.mockResolvedValue(walletAccounts);
  listPluggyAccounts.mockResolvedValue(pluggyAccounts);
  syncPluggy.mockResolvedValue(emptyReport);
});

afterEach(() => cleanup());

describe('pluggy +page sync report', () => {
  it('syncs the chosen bank account into the chosen wallet and shows the report', async () => {
    const submit = await readyPage();
    expect((submit as HTMLButtonElement).disabled).toBe(true);
    await selectOption(
      screen.getByLabelText(/Pluggy account/) as HTMLSelectElement,
      'pluggy-bank-1',
    );
    await selectOption(
      screen.getByLabelText(/Monip wallet/) as HTMLSelectElement,
      '3',
    );
    await waitFor(() => {
      expect((submit as HTMLButtonElement).disabled).toBe(false);
    });

    syncPluggy.mockResolvedValue(reportWithSkipped);
    await fireEvent.click(submit);

    await waitFor(() => {
      expect(syncPluggy).toHaveBeenCalledTimes(1);
    });
    // Blank dates are omitted so the server applies its 90-day default.
    expect(syncPluggy.mock.calls[0]![0]).toEqual({
      credentials: storedCredentials,
      wallet_account_id: 3,
      pluggy_account_id: 'pluggy-bank-1',
    });
    expect(listPluggyAccounts).toHaveBeenCalledWith(storedCredentials);

    expect(
      await screen.findByRole('heading', { name: 'Sync report' }),
    ).toBeTruthy();
    expect(
      screen.getByText('Created').nextElementSibling?.textContent,
    ).toContain('2');
    expect(
      screen.getByText('Duplicates').nextElementSibling?.textContent,
    ).toContain('1');
    expect(
      screen.getByText('Skipped (pending)').nextElementSibling?.textContent,
    ).toContain('1');
    expect(screen.getByText(/Loja do Ze/)).toBeTruthy();

    // Skipped transactions are listed individually, with their reason.
    expect(
      await screen.findByRole('heading', { name: 'Skipped transactions' }),
    ).toBeTruthy();
    expect(screen.getByText('Scheduled payment')).toBeTruthy();
    expect(screen.getByText('Landlord')).toBeTruthy();
    expect(screen.getByText('Pending')).toBeTruthy();
    expect(screen.getByText('Sem contraparte')).toBeTruthy();
    expect(screen.getByText('No counterparty')).toBeTruthy();
  });
});

describe('pluggy +page account selection', () => {
  it('ignores the external account and disables sync for a credit account', async () => {
    const submit = await readyPage();
    const walletSelect = screen.getByLabelText(
      /Monip wallet/,
    ) as HTMLSelectElement;
    const optionValues = Array.from(walletSelect.options).map(
      (option) => option.value,
    );
    // Only wallet-kind Monip accounts are offered.
    expect(optionValues).toEqual(['', '1', '3']);

    await selectOption(
      screen.getByLabelText(/Pluggy account/) as HTMLSelectElement,
      'pluggy-credit-1',
    );
    await selectOption(walletSelect, '1');
    expect((submit as HTMLButtonElement).disabled).toBe(true);
  });

  it('sends explicit dates when both are filled in', async () => {
    const submit = await pickBankAndWallet('1');
    await fireEvent.input(screen.getByLabelText(/From/), {
      target: { value: '2026-01-01' },
    });
    await fireEvent.input(screen.getByLabelText(/To/), {
      target: { value: '2026-03-31' },
    });
    await fireEvent.click(submit);

    await waitFor(() => {
      expect(syncPluggy).toHaveBeenCalledTimes(1);
    });
    expect(syncPluggy.mock.calls[0]![0]).toEqual({
      credentials: storedCredentials,
      wallet_account_id: 1,
      pluggy_account_id: 'pluggy-bank-1',
      date_from: '2026-01-01',
      date_to: '2026-03-31',
    });
  });
});

describe('pluggy +page credential prompt', () => {
  it('asks for credentials when none are stored and does not call Pluggy', async () => {
    window.localStorage.removeItem('monip:pluggy-credentials');
    render(Page);

    expect(await screen.findByLabelText(/Client secret/)).toBeTruthy();
    expect(screen.getByLabelText(/Client ID/)).toBeTruthy();
    expect(screen.getByLabelText(/Item ID/)).toBeTruthy();
    expect(listPluggyAccounts).not.toHaveBeenCalled();
    expect(
      screen.queryByRole('button', { name: 'Sync transactions' }),
    ).toBeNull();
  });

  it('explains that Pluggy is not enabled on this server when the flag is off', async () => {
    getFeatures.mockResolvedValue({ pluggy: false });
    render(Page);

    await waitFor(() => {
      expect(
        screen.getByText(/Pluggy is not enabled on this server/),
      ).toBeTruthy();
    });
    expect(listPluggyAccounts).not.toHaveBeenCalled();
  });
});

describe('pluggy +page credentials form', () => {
  it('offers Change credentials when loading with stored credentials fails', async () => {
    listPluggyAccounts.mockRejectedValue(
      new ApiError(500, 'internal server error'),
    );
    render(Page);

    const change = await screen.findByRole('button', {
      name: 'Change credentials',
    });
    await fireEvent.click(change);

    expect(await screen.findByLabelText(/Client secret/)).toBeTruthy();
    expect(window.localStorage.getItem('monip:pluggy-credentials')).toBeNull();
  });

  it('does not save credentials that Pluggy rejects', async () => {
    window.localStorage.removeItem('monip:pluggy-credentials');
    listPluggyAccounts.mockRejectedValue(
      new ApiError(422, 'pluggy rejected the credentials'),
    );
    render(Page);
    await screen.findByLabelText(/Client secret/);
    await fillCredentialForm('cid', 'wrong', 'item-1');
    await fireEvent.click(
      screen.getByRole('button', { name: 'Save credentials' }),
    );

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('rejected the credentials');
    expect(listPluggyAccounts).toHaveBeenCalledWith({
      client_id: 'cid',
      client_secret: 'wrong',
      item_id: 'item-1',
    });
    expect(window.localStorage.getItem('monip:pluggy-credentials')).toBeNull();
    expect(screen.getByLabelText(/Client secret/)).toBeTruthy();
  });

  it('saves credentials Pluggy accepts and shows the sync form', async () => {
    window.localStorage.removeItem('monip:pluggy-credentials');
    render(Page);
    await screen.findByLabelText(/Client secret/);
    await fillCredentialForm(
      storedCredentials.client_id,
      storedCredentials.client_secret,
      storedCredentials.item_id,
    );
    await fireEvent.click(
      screen.getByRole('button', { name: 'Save credentials' }),
    );

    expect(
      await screen.findByRole('button', { name: 'Sync transactions' }),
    ).toBeTruthy();
    expect(
      JSON.parse(
        window.localStorage.getItem('monip:pluggy-credentials') ?? 'null',
      ),
    ).toEqual(storedCredentials);
  });
});

describe('pluggy +page credential form layout', () => {
  it('renders the credential error inside the form card', async () => {
    window.localStorage.removeItem('monip:pluggy-credentials');
    listPluggyAccounts.mockRejectedValue(
      new ApiError(422, 'pluggy rejected the credentials'),
    );
    render(Page);
    await screen.findByLabelText(/Client secret/);
    await fillCredentialForm('cid', 'wrong', 'item-1');
    const save = screen.getByRole('button', { name: 'Save credentials' });
    await fireEvent.click(save);

    const alert = await screen.findByRole('alert');
    expect(save.closest('form')?.contains(alert)).toBe(true);
    expect(save.classList.contains('btn-primary')).toBe(true);
  });
});

async function syncShowingOpeningDifference() {
  const submit = await pickBankAndWallet('1');
  syncPluggy.mockResolvedValue({
    ...emptyReport,
    created: 2,
    pluggy_balance_cents: 20000,
    wallet_balance_cents: 7410,
    implied_opening_cents: 12590,
  });
  postPluggyOpeningBalance.mockResolvedValue({
    already_posted: false,
    transaction: {
      id: 9,
      date: '2026-01-09',
      description: 'Pluggy opening balance',
      category_id: null,
      legs: [],
    },
  });
  await fireEvent.click(submit);
}

describe('pluggy +page opening balance', () => {
  it('explains the difference in plain language and posts only on the explicit button', async () => {
    await syncShowingOpeningDifference();

    expect(
      await screen.findByRole('heading', {
        name: 'Balance check against Pluggy',
      }),
    ).toBeTruthy();
    expect(document.body.textContent).toContain('200,00');
    expect(document.body.textContent).toContain('74,10');
    expect(document.body.textContent).toContain('125,90');
    // Posting is never automatic: nothing was sent before the click.
    expect(postPluggyOpeningBalance).not.toHaveBeenCalled();

    const post = await screen.findByRole('button', {
      name: /Post opening balance of/,
    });
    await fireEvent.click(post);

    await waitFor(() => {
      expect(postPluggyOpeningBalance).toHaveBeenCalledTimes(1);
    });
    expect(postPluggyOpeningBalance.mock.calls[0]![0]).toEqual({
      wallet_account_id: 1,
      pluggy_account_id: 'pluggy-bank-1',
      amount_cents: 12590,
    });
    expect(await screen.findByText(/Opening balance posted/)).toBeTruthy();
  });

  it('shows a plain match message when the balances already agree', async () => {
    const submit = await pickBankAndWallet('1');
    syncPluggy.mockResolvedValue({
      ...emptyReport,
      pluggy_balance_cents: 7410,
      wallet_balance_cents: 7410,
      implied_opening_cents: 0,
    });
    await fireEvent.click(submit);

    expect(await screen.findByText(/They match/)).toBeTruthy();
    expect(
      screen.queryByRole('button', { name: /Post opening balance of/ }),
    ).toBeNull();
    expect(postPluggyOpeningBalance).not.toHaveBeenCalled();
  });
});

describe('pluggy +page sync errors', () => {
  it('shows the sync error and keeps the form when syncing fails', async () => {
    const submit = await pickBankAndWallet('1');
    syncPluggy.mockRejectedValue(
      new Error('pluggy sync failed: upstream error: boom'),
    );
    await fireEvent.click(submit);

    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain(
        'upstream error: boom',
      );
    });
    expect(screen.queryByRole('heading', { name: 'Sync report' })).toBeNull();
    expect((submit as HTMLButtonElement).disabled).toBe(false);
  });

  it('clears the token and goes to login when loading returns 401', async () => {
    listPluggyAccounts.mockRejectedValue(new ApiError(401, 'unauthorized'));
    render(Page);

    await waitFor(() => {
      expect(navigation.goto).toHaveBeenCalledWith('/login');
    });
    expect(window.localStorage.getItem('monip:token')).toBeNull();
    expect(navigation.invalidateAll).toHaveBeenCalled();
  });
});
