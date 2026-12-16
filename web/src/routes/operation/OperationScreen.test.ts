// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import OperationScreen from './OperationScreen.svelte';
import type { Account, NewTransaction } from '../../lib/types';

const accounts: Account[] = [
  { id: 1, name: 'Wallet', kind: 'wallet' },
  { id: 2, name: 'Padaria', kind: 'external' }
];

function setup(onSubmit = vi.fn(async (_tx: NewTransaction): Promise<boolean> => true)) {
  render(OperationScreen, { props: { accounts, categories: [], onSubmit } });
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

describe('OperationScreen', () => {
  it('shows the amount as a full-screen entry field starting at 0,00', () => {
    setup();
    const input = screen.getByRole('textbox', { name: 'Amount' }) as HTMLInputElement;
    expect(input.value).toBe('0,00');
    expect((screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement).disabled).toBe(
      true
    );
  });

  it('builds cents from the typed digits and enables Continue', async () => {
    setup();
    await typeAmount('1250');

    const input = screen.getByRole('textbox', { name: 'Amount' }) as HTMLInputElement;
    expect(input.value).toBe('12,50');
    expect((screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement).disabled).toBe(
      false
    );

    await press('Clear');
    expect(input.value).toBe('0,00');
  });

  it('builds cents from physical keyboard digits when the field is not focused', async () => {
    setup();
    for (const key of ['1', '2', '5', '0']) await pressKey(key);

    const input = screen.getByRole('textbox', { name: 'Amount' }) as HTMLInputElement;
    expect(input.value).toBe('12,50');

    await pressKey('Backspace');
    expect(input.value).toBe('1,25');
  });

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
      { account_id: 2, amount_cents: 1250 }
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
      { account_id: 2, amount_cents: 500 }
    ]);
  });
  it('stays on details and shows the error when saving fails', async () => {
    setup(
      vi.fn(async (_tx: NewTransaction) => {
        throw new Error('server exploded');
      })
    );
    await typeAmount('100');
    await press('Continue');
    await press(/Wallet/);
    await press(/Padaria/);
    await press('Confirm operation');

    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('server exploded');
    });
    expect(screen.getByRole('heading', { name: 'Details' })).toBeTruthy();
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
    const input = screen.getByRole('textbox', { name: 'Amount' }) as HTMLInputElement;
    expect(input.value).toBe('0,00');
  });
});
