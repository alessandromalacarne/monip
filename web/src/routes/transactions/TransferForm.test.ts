// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import TransferForm from './TransferForm.svelte';
import { setLocale } from '../../lib/i18n/locale.svelte';
import type { Account, NewTransaction } from '../../lib/types';

const accounts: Account[] = [
  { id: 1, name: 'Wallet', kind: 'wallet', parent_account_id: null },
  { id: 2, name: 'Padaria', kind: 'external', parent_account_id: null },
];

afterEach(() => {
  cleanup();
  setLocale('en');
});

describe('TransferForm', () => {
  it('submits amount/from/to as two internally derived signed legs', async () => {
    const onSubmit = vi.fn(async (_tx: NewTransaction) => {});
    render(TransferForm, {
      props: {
        accounts,
        categories: [],
        initial: null,
        onSubmit,
        onCancel: vi.fn(),
      },
    });

    const amount = screen.getByPlaceholderText('0.00');
    await fireEvent.input(amount, { target: { value: '12,50' } });

    const submit = screen.getByRole('button', { name: 'Add transfer' });
    expect((submit as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.click(submit);

    expect(onSubmit).toHaveBeenCalledTimes(1);
    const payload = onSubmit.mock.calls[0]![0];
    expect(payload.legs).toEqual([
      { account_id: 1, amount_cents: -1250 },
      { account_id: 2, amount_cents: 1250 },
    ]);
    expect(payload.category_id).toBeNull();
    // Blank description defaults to the destination account name.
    expect(payload.description).toBe('Padaria');
    expect(payload.date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it('disables submit until a positive amount is entered', () => {
    render(TransferForm, {
      props: {
        accounts,
        categories: [],
        initial: null,
        onSubmit: vi.fn(async (_tx: NewTransaction) => {}),
        onCancel: vi.fn(),
      },
    });

    const submit = screen.getByRole('button', { name: 'Add transfer' });
    expect((submit as HTMLButtonElement).disabled).toBe(true);
  });
});

describe('TransferForm i18n', () => {
  it('renders in pt-BR and reacts to a locale switch', async () => {
    setLocale('pt-BR');
    render(TransferForm, {
      props: {
        accounts,
        categories: [],
        initial: null,
        onSubmit: vi.fn(async (_tx: NewTransaction) => {}),
        onCancel: vi.fn(),
      },
    });

    expect(screen.getByPlaceholderText('0,00')).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Adicionar transferência' }),
    ).toBeTruthy();

    setLocale('en');
    expect(
      await screen.findByRole('button', { name: 'Add transfer' }),
    ).toBeTruthy();
    expect(screen.getByPlaceholderText('0.00')).toBeTruthy();
  });
});
