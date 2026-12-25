// @vitest-environment happy-dom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import OperationScreen from './OperationScreen.svelte';
import type { Account, Category, NewTransaction } from '../../lib/types';

const accounts: Account[] = [
  { id: 1, name: 'Wallet', kind: 'wallet', parent_account_id: null },
  { id: 2, name: 'Padaria', kind: 'external', parent_account_id: null },
];

function setup(
  onSubmit = vi.fn(async (_tx: NewTransaction): Promise<boolean> => true),
  categories: Category[] = [],
  accountsList: Account[] = accounts,
) {
  render(OperationScreen, {
    props: { accounts: accountsList, categories, onSubmit },
  });
  return onSubmit;
}

const threeAccounts: Account[] = [
  { id: 1, name: 'Wallet', kind: 'wallet', parent_account_id: null },
  { id: 2, name: 'Padaria', kind: 'external', parent_account_id: null },
  { id: 3, name: 'Bank', kind: 'external', parent_account_id: null },
];

async function typeSearch(text: string) {
  const search = screen.getByLabelText(/Search accounts/);
  await fireEvent.input(search, { target: { value: text } });
  return search;
}

async function toDetails(
  onSubmit = vi.fn(async (_tx: NewTransaction): Promise<boolean> => true),
  categories: Category[] = [],
) {
  setup(onSubmit, categories);
  await typeAmount('1250');
  await press('Continue');
  await press(/Wallet/);
  await press(/Padaria/);
  return onSubmit;
}

async function typeAmount(digits: string) {
  const input = screen.getByRole('textbox', { name: 'Amount' });
  await fireEvent.input(input, { target: { value: digits } });
}

async function press(label: string | RegExp) {
  await fireEvent.click(screen.getByRole('button', { name: label }));
}

async function pressKey(key: string) {
  await fireEvent.keyDown(window, { key });
}

afterEach(() => cleanup());

describe('OperationScreen amount entry', () => {
  it('shows the amount as a full-screen entry field starting at 0,00', () => {
    setup();
    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('0,00');
    expect(
      (screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it('builds cents from the typed digits and enables Continue', async () => {
    setup();
    await typeAmount('1250');

    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('12,50');
    expect(
      (screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);

    await press('Clear');
    expect(input.value).toBe('0,00');
  });

  it('builds cents from physical keyboard digits when the field is not focused', async () => {
    setup();
    for (const key of ['1', '2', '5', '0']) await pressKey(key);

    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('12,50');

    await pressKey('Backspace');
    expect(input.value).toBe('1,25');
  });

  it('ignores a typed amount above the maximum but accepts the maximum itself', async () => {
    setup();
    await typeAmount('999999999999'); // 12 digits, above MAX_DIGIT_ENTRY_CENTS
    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('0,00');
    expect(
      (screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);

    await typeAmount('99999999999'); // exactly R$ 999.999.999,99 in cents
    expect(input.value).toBe('999.999.999,99');
    expect(
      (screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);
  });
});

describe('OperationScreen step flow', () => {
  it('runs amount -> from -> to -> details and submits two signed legs', async () => {
    const onSubmit = setup();
    await typeAmount('1250');
    await press('Continue');

    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();
    await press(/Wallet/);

    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();
    // The chosen origin is not offered again as destination.
    expect(screen.queryByRole('button', { name: /Wallet/ })).toBeNull();
    await press(/Padaria/);

    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();
    expect(screen.getByText(/Wallet.*Padaria/)).toBeTruthy();

    await press('Confirm operation');
    expect(onSubmit).toHaveBeenCalledTimes(1);
    const payload = onSubmit.mock.calls[0]![0];
    expect(payload.legs).toEqual([
      { account_id: 1, amount_cents: -1250 },
      { account_id: 2, amount_cents: 1250 },
    ]);
    // Blank description defaults to the destination account name.
    expect(payload.description).toBe('Padaria');
    expect(payload.date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    expect(screen.getByRole('heading', { name: 'Approved' })).toBeTruthy();
  });

  it('does not pick an account by number key (number picking removed, see #14), and Back keeps the amount', async () => {
    const onSubmit = setup();
    await typeAmount('500');
    await press('Continue');

    // No number badges: accounts are picked by tap until name search lands (#14).
    expect(screen.queryByRole('button', { name: /^1 Wallet/ })).toBeNull();

    await pressKey('2');
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();

    await press(/Wallet/);
    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();

    await pressKey('1');
    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();

    await press('Back');
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();

    await press(/Wallet/);
    await press(/Padaria/);
    await press('Confirm operation');

    expect(onSubmit.mock.calls[0]![0].legs).toEqual([
      { account_id: 1, amount_cents: -500 },
      { account_id: 2, amount_cents: 500 },
    ]);
  });
});

describe('OperationScreen save outcomes', () => {
  it('stays on details and shows the error when saving fails', async () => {
    setup(
      vi.fn(async (_tx: NewTransaction) => {
        throw new Error('server exploded');
      }),
    );
    await typeAmount('100');
    await press('Continue');
    await press(/Wallet/);
    await press(/Padaria/);
    await press('Confirm operation');

    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain(
        'server exploded',
      );
    });
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();
  });

  it('does not advance to Approved when the save reports it did not save (handled 401)', async () => {
    // A save that handles a 401 itself (clear token, redirect to login)
    // resolves without saving; confirm must not treat that as success.
    const onSubmit = await toDetails(
      vi.fn(async (_tx: NewTransaction) => false),
    );
    await press('Confirm operation');
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();
    expect(screen.queryByRole('heading', { name: 'Approved' })).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('retries the same entry after a save failure and then approves', async () => {
    let attempts = 0;
    const onSubmit = await toDetails(
      vi.fn(async (_tx: NewTransaction): Promise<boolean> => {
        attempts += 1;
        if (attempts === 1) throw new Error('server exploded');
        return true;
      }),
    );
    await press('Confirm operation');
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain(
        'server exploded',
      );
    });
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();

    await press('Confirm operation');
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Approved' })).toBeTruthy();
    });
    expect(onSubmit).toHaveBeenCalledTimes(2);
    expect(onSubmit.mock.calls[1]![0]).toEqual(onSubmit.mock.calls[0]![0]);
  });
});

describe('OperationScreen details step', () => {
  it('Enter in the details description field submits', async () => {
    const onSubmit = await toDetails();
    const description = screen.getByPlaceholderText(/Padaria/);
    await fireEvent.keyDown(description, { key: 'Enter' });
    await waitFor(() => {
      expect(onSubmit).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByRole('heading', { name: 'Approved' })).toBeTruthy();
  });

  it('submits a custom description, date and category', async () => {
    const onSubmit = await toDetails(
      vi.fn(async (_tx: NewTransaction): Promise<boolean> => true),
      [{ id: 7, name: 'Food' }],
    );
    await fireEvent.input(screen.getByPlaceholderText(/Padaria/), {
      target: { value: '  Lunch  ' },
    });
    await fireEvent.input(screen.getByLabelText(/Date/), {
      target: { value: '2026-01-15' },
    });

    const category = screen.getByRole('combobox') as HTMLSelectElement;
    // happy-dom's :checked does not match a selected <option>, and Svelte's
    // select binding looks the value up via querySelector(':checked').
    // Shim just that query so the binding sees the chosen option.
    const originalQuerySelector = category.querySelector.bind(category);
    category.querySelector = ((selector: string) =>
      selector === ':checked'
        ? category.options[category.selectedIndex]
        : originalQuerySelector(selector)) as typeof category.querySelector;
    category.selectedIndex = 1;
    category.dispatchEvent(new window.Event('change', { bubbles: true }));

    await press('Confirm operation');
    expect(onSubmit).toHaveBeenCalledTimes(1);
    const payload = onSubmit.mock.calls[0]![0];
    expect(payload.description).toBe('Lunch');
    expect(payload.date).toBe('2026-01-15');
    expect(payload.category_id).toBe(7);
  });
});

describe('OperationScreen Enter key', () => {
  it('does not submit when Enter is pressed on the focused Back button', async () => {
    const onSubmit = setup();
    await typeAmount('1250');
    await press('Continue');
    await press(/Wallet/);
    await press(/Padaria/);

    const back = screen.getByRole('button', { name: 'Back' });
    back.focus();
    await fireEvent.keyDown(back, { key: 'Enter' });

    // The keydown handler must leave Enter to the button's native activation;
    // in a real browser the native click then goes back. Here we pin the
    // harmful half: no transfer is submitted by the keydown itself.
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('does not advance when Enter is pressed on the focused Clear button', async () => {
    const onSubmit = setup();
    await typeAmount('1250');

    const clear = screen.getByRole('button', { name: 'Clear' });
    clear.focus();
    await fireEvent.keyDown(clear, { key: 'Enter' });

    expect(screen.getByRole('heading', { name: 'Amount' })).toBeTruthy();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('Enter in the amount field advances, and Enter at zero does not', async () => {
    setup();
    const input = screen.getByRole('textbox', { name: 'Amount' });
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(screen.getByRole('heading', { name: 'Amount' })).toBeTruthy();

    await typeAmount('1250');
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();
  });

  it('Enter outside a field on the amount step advances', async () => {
    setup();
    await typeAmount('1250');
    await pressKey('Enter');
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();
  });
});

describe('OperationScreen Escape key', () => {
  it('Esc outside fields walks back details -> to -> from -> amount and clears at amount', async () => {
    await toDetails();
    await pressKey('Escape');
    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();

    await pressKey('Escape');
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();

    await pressKey('Escape');
    expect(screen.getByRole('heading', { name: 'Amount' })).toBeTruthy();
    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('12,50'); // amount kept while walking back

    await pressKey('Escape');
    expect(input.value).toBe('0,00');
  });

  it('Esc in the amount field clears the amount', async () => {
    setup();
    await typeAmount('1250');
    const input = screen.getByRole('textbox', { name: 'Amount' });
    await fireEvent.keyDown(input, { key: 'Escape' });
    expect((input as HTMLInputElement).value).toBe('0,00');
  });

  it('Esc in the details description field goes back to To', async () => {
    await toDetails();
    const description = screen.getByPlaceholderText(/Padaria/);
    await fireEvent.keyDown(description, { key: 'Escape' });
    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();
  });
});

describe('OperationScreen account search', () => {
  it('filters From accounts by a case-insensitive name search (#14)', async () => {
    setup(
      vi.fn(async (_tx: NewTransaction): Promise<boolean> => true),
      [],
      threeAccounts,
    );
    await typeAmount('100');
    await press('Continue');

    await typeSearch('wal');
    expect(screen.getByRole('button', { name: /Wallet/ })).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Padaria/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /Bank/ })).toBeNull();

    await typeSearch('PAD');
    expect(screen.queryByRole('button', { name: /Wallet/ })).toBeNull();
    expect(screen.getByRole('button', { name: /Padaria/ })).toBeTruthy();

    await typeSearch('');
    expect(screen.getByRole('button', { name: /Wallet/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Padaria/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Bank/ })).toBeTruthy();
  });

  it('Enter in the account search picks the first match on From and on To (#14)', async () => {
    const onSubmit = setup();
    await typeAmount('1250');
    await press('Continue');

    const fromSearch = await typeSearch('wal');
    await fireEvent.keyDown(fromSearch, { key: 'Enter' });
    expect(screen.getByRole('heading', { name: 'To' })).toBeTruthy();

    const toSearch = await typeSearch('pad');
    await fireEvent.keyDown(toSearch, { key: 'Enter' });
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();

    await press('Confirm operation');
    expect(onSubmit.mock.calls[0]![0].legs).toEqual([
      { account_id: 1, amount_cents: -1250 },
      { account_id: 2, amount_cents: 1250 },
    ]);
  });

  it('shows no-match state in account search and Enter picks nothing (#14)', async () => {
    setup();
    await typeAmount('100');
    await press('Continue');

    const search = await typeSearch('zzz');
    expect(screen.getByText(/No accounts match/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Wallet/ })).toBeNull();

    await fireEvent.keyDown(search, { key: 'Enter' });
    expect(screen.getByRole('heading', { name: 'From' })).toBeTruthy();
  });
});

describe('OperationScreen search state and restart', () => {
  it('Esc in the account search goes back to Amount keeping the amount (#14)', async () => {
    setup();
    await typeAmount('500');
    await press('Continue');

    const search = await typeSearch('wal');
    await fireEvent.keyDown(search, { key: 'Escape' });
    expect(screen.getByRole('heading', { name: 'Amount' })).toBeTruthy();
    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('5,00');
  });

  it('clears the account search when moving between steps (#14)', async () => {
    setup(
      vi.fn(async (_tx: NewTransaction): Promise<boolean> => true),
      [],
      threeAccounts,
    );
    await typeAmount('100');
    await press('Continue');

    await typeSearch('wal');
    await press(/Wallet/);
    // To step starts unfiltered (origin excluded, the rest offered).
    expect(screen.getByRole('button', { name: /Padaria/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Bank/ })).toBeTruthy();

    await press('Back');
    // Back on From also starts unfiltered.
    expect(screen.getByRole('button', { name: /Wallet/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Padaria/ })).toBeTruthy();
    expect(screen.getByRole('button', { name: /Bank/ })).toBeTruthy();
  });

  it('starts a fresh operation from the approved screen', async () => {
    setup();
    await typeAmount('100');
    await press('Continue');
    await press(/Wallet/);
    await press(/Padaria/);
    await press('Confirm operation');
    expect(screen.getByRole('heading', { name: 'Approved' })).toBeTruthy();

    await press('New operation');
    expect(screen.getByRole('heading', { name: 'Amount' })).toBeTruthy();
    const input = screen.getByRole('textbox', {
      name: 'Amount',
    }) as HTMLInputElement;
    expect(input.value).toBe('0,00');
  });
});
