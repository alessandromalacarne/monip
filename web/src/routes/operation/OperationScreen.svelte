<script lang="ts">
  import { todayIso } from '../../lib/date';
  import {
    appendDigit,
    backspaceDigit,
    MAX_DIGIT_ENTRY_CENTS,
  } from '../../lib/digitEntry';
  import { centsToDecimalInput, formatCents } from '../../lib/money';
  import type { Account, Category, NewTransaction } from '../../lib/types';

  interface Props {
    accounts: Account[];
    categories: Category[];
    // Resolves true only when the transaction was actually saved. A save
    // that handles a failure itself (401: clear token, redirect to login)
    // resolves false instead of throwing, so confirm does not claim success.
    onSubmit: (transaction: NewTransaction) => Promise<boolean>;
  }

  let { accounts, categories, onSubmit }: Props = $props();

  type Step = 'amount' | 'from' | 'to' | 'details' | 'approved';

  let step = $state<Step>('amount');
  let cents = $state(0);
  let fromId = $state<number | null>(null);
  let toId = $state<number | null>(null);
  let description = $state('');
  let date = $state(todayIso());
  let categoryId = $state<number | ''>('');
  let error = $state<string | null>(null);
  let submitting = $state(false);
  let amountInput = $state<HTMLInputElement>();
  let accountQuery = $state('');
  let accountSearchInput = $state<HTMLInputElement>();

  // Land on the amount field with the (real or on-screen) keyboard ready.
  $effect(() => {
    if (step === 'amount') amountInput?.focus();
    else if (step === 'from' || step === 'to') accountSearchInput?.focus();
  });

  const fromAccount = $derived(
    accounts.find((account) => account.id === fromId),
  );
  const toAccount = $derived(accounts.find((account) => account.id === toId));
  const toOptions = $derived(
    accounts.filter((account) => account.id !== fromId),
  );

  // Account search matches a case-insensitive substring of the account name.
  function matchesAccountQuery(account: Account) {
    const query = accountQuery.trim().toLowerCase();
    return query === '' || account.name.toLowerCase().includes(query);
  }
  const visibleFromAccounts = $derived(accounts.filter(matchesAccountQuery));
  const visibleToAccounts = $derived(toOptions.filter(matchesAccountQuery));

  function chooseFrom(account: Account) {
    if (submitting) return;
    fromId = account.id;
    toId = null;
    accountQuery = '';
    step = 'to';
  }

  function chooseTo(account: Account) {
    if (submitting) return;
    toId = account.id;
    accountQuery = '';
    step = 'details';
  }

  function chooseFirstVisibleAccount() {
    if (submitting) return;
    if (step === 'from') {
      const first = visibleFromAccounts[0];
      if (first) chooseFrom(first);
    } else if (step === 'to') {
      const first = visibleToAccounts[0];
      if (first) chooseTo(first);
    }
  }

  // Typed digits outside the amount field (physical keyboard / numpad)
  // build the amount on the amount step. Accounts are picked by name
  // search instead of by number (#14).
  function pressDigit(digit: number) {
    if (step === 'amount' && !submitting) {
      cents = appendDigit(cents, digit);
    }
  }

  function pressBackspace() {
    if (submitting || step !== 'amount') return;
    cents = backspaceDigit(cents);
  }

  function clearAmount() {
    if (!submitting) cents = 0;
  }

  function reset() {
    step = 'amount';
    cents = 0;
    fromId = null;
    toId = null;
    description = '';
    date = todayIso();
    categoryId = '';
    accountQuery = '';
    error = null;
  }

  function goBack() {
    if (submitting) return;
    error = null;
    accountQuery = '';
    switch (step) {
      case 'amount':
        cents = 0;
        break;
      case 'from':
        step = 'amount';
        break;
      case 'to':
        fromId = null;
        step = 'from';
        break;
      case 'details':
        toId = null;
        step = 'to';
        break;
      case 'approved':
        reset();
        break;
    }
  }

  function onAmountInput(event: Event & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget;
    const digits = input.value.replace(/\D/g, '');
    const candidate = digits === '' ? 0 : Number(digits);
    if (candidate <= MAX_DIGIT_ENTRY_CENTS) {
      cents = candidate;
    } else {
      // Reject the over-maximum entry visibly: without this the field would
      // keep showing the typed digits while cents stays unchanged.
      input.value = centsToDecimalInput(cents);
    }
    queueMicrotask(() => {
      try {
        input.setSelectionRange(input.value.length, input.value.length);
      } catch {
        // Selection is a nicety for the amount field, never a failure.
      }
    });
  }

  async function confirm() {
    if (submitting) return;
    if (step === 'amount') {
      if (cents > 0) step = 'from';
      return;
    }
    if (step === 'approved') {
      reset();
      return;
    }
    if (step !== 'details' || fromId === null || toId === null) return;

    submitting = true;
    error = null;
    try {
      const saved = await onSubmit({
        date,
        description: description.trim() || toAccount?.name || 'Transfer',
        category_id: categoryId === '' ? null : categoryId,
        legs: [
          { account_id: fromId, amount_cents: -cents },
          { account_id: toId, amount_cents: cents },
        ],
      });
      // Only a real save advances to Approved. False means the save handled
      // the failure itself (401 redirect in flight); stay on Details.
      if (saved) step = 'approved';
    } catch (err) {
      error = err instanceof Error ? err.message : 'Could not save transaction';
    } finally {
      submitting = false;
    }
  }

  function onWindowKeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement | null;
    const field =
      target && typeof target.closest === 'function'
        ? target.closest('input, select, textarea')
        : null;
    // Enter on a focused button or link keeps its native activation (the
    // click); routing it to confirm() would submit from Back/Clear instead.
    const interactive =
      target && typeof target.closest === 'function'
        ? target.closest('button, a')
        : null;
    if (field) {
      // Enter confirms from the amount/details fields and picks the first
      // search match on the from/to steps; other keys keep their native
      // field behaviour.
      if (event.key === 'Enter' && field.tagName !== 'SELECT') {
        if (step === 'amount' || step === 'details') {
          event.preventDefault();
          void confirm();
        } else if (step === 'from' || step === 'to') {
          event.preventDefault();
          chooseFirstVisibleAccount();
        }
      } else if (event.key === 'Escape' && field.tagName !== 'SELECT') {
        if (step === 'amount') clearAmount();
        else goBack();
      }
      return;
    }
    if (/^\d$/.test(event.key)) {
      pressDigit(Number(event.key));
    } else if (event.key === 'Backspace') {
      event.preventDefault();
      pressBackspace();
    } else if (event.key === 'Enter' && !interactive) {
      void confirm();
    } else if (event.key === 'Escape') {
      goBack();
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<section class="operation-screen" aria-label="Operation">
  <div class="screen-inner">
    <div class="screen-top">
      <span class="brand">monip</span>
      <span class="sub">operation</span>
      <a class="exit" href="/">Exit</a>
    </div>

    {#if step === 'amount'}
      <div class="step">
        <h2>Amount</h2>
        <label class="amount-label">
          <span class="visually-hidden">Amount</span>
          <input
            class="amount-input"
            type="text"
            inputmode="numeric"
            autocomplete="off"
            aria-label="Amount"
            placeholder="0,00"
            value={centsToDecimalInput(cents)}
            oninput={onAmountInput}
            bind:this={amountInput}
          />
        </label>
        <p class="hint">
          Type the amount — digits build the cents (1250 → R$ 12,50) — then
          press Enter or Continue.
        </p>
      </div>
    {:else if step === 'from'}
      <div class="step">
        <h2>From</h2>
        <p class="hint">
          {formatCents(cents)} · tap an account or search by name
        </p>
        <label class="account-search">
          <span class="visually-hidden">Search accounts</span>
          <input
            type="search"
            aria-label="Search accounts"
            placeholder="Search by name"
            autocomplete="off"
            bind:value={accountQuery}
            bind:this={accountSearchInput}
            disabled={submitting}
          />
        </label>
        {#if visibleFromAccounts.length === 0}
          <p class="hint">No accounts match your search.</p>
        {/if}
        <div class="account-list">
          {#each visibleFromAccounts as account (account.id)}
            <button
              type="button"
              class="account-option"
              onclick={() => chooseFrom(account)}
              disabled={submitting}
            >
              <span class="account-name">{account.name}</span>
              <span class="account-kind">{account.kind}</span>
            </button>
          {/each}
        </div>
      </div>
    {:else if step === 'to'}
      <div class="step">
        <h2>To</h2>
        <p class="hint">
          {formatCents(cents)} · {fromAccount?.name} → tap an account or search by
          name
        </p>
        <label class="account-search">
          <span class="visually-hidden">Search accounts</span>
          <input
            type="search"
            aria-label="Search accounts"
            placeholder="Search by name"
            autocomplete="off"
            bind:value={accountQuery}
            bind:this={accountSearchInput}
            disabled={submitting}
          />
        </label>
        {#if visibleToAccounts.length === 0}
          <p class="hint">No accounts match your search.</p>
        {/if}
        <div class="account-list">
          {#each visibleToAccounts as account (account.id)}
            <button
              type="button"
              class="account-option"
              onclick={() => chooseTo(account)}
              disabled={submitting}
            >
              <span class="account-name">{account.name}</span>
              <span class="account-kind">{account.kind}</span>
            </button>
          {/each}
        </div>
      </div>
    {:else if step === 'details'}
      <div class="step">
        <h2>Details</h2>
        <p class="summary">
          {formatCents(cents)} · {fromAccount?.name} → {toAccount?.name}
        </p>
        <div class="details-fields">
          <label>
            Description
            <input
              type="text"
              bind:value={description}
              placeholder={toAccount?.name ?? 'Description'}
              disabled={submitting}
            />
          </label>
          <label>
            Date
            <input
              type="date"
              bind:value={date}
              required
              disabled={submitting}
            />
          </label>
          <label>
            Category
            <select bind:value={categoryId} disabled={submitting}>
              <option value="">None</option>
              {#each categories as category (category.id)}
                <option value={category.id}>{category.name}</option>
              {/each}
            </select>
          </label>
        </div>
        {#if error}
          <p class="screen-error" role="alert">{error}</p>
        {/if}
        <p class="hint">
          {submitting
            ? 'Processing…'
            : 'Optional — press Enter or Confirm operation.'}
        </p>
      </div>
    {:else}
      <div class="step">
        <p class="approved-icon" aria-hidden="true">✓</p>
        <h2>Approved</h2>
        <p class="approved-amount">{formatCents(cents)}</p>
        <p class="summary">{fromAccount?.name} → {toAccount?.name}</p>
        {#if description.trim()}
          <p class="summary">{description.trim()}</p>
        {/if}
        <p class="summary">{date}</p>
      </div>
    {/if}

    <div class="actions">
      {#if step === 'amount'}
        <button
          type="button"
          class="action secondary"
          onclick={clearAmount}
          disabled={cents === 0 || submitting}
        >
          Clear
        </button>
        <button
          type="button"
          class="action primary"
          onclick={() => void confirm()}
          disabled={cents === 0 || submitting}
        >
          Continue
        </button>
      {:else if step === 'from' || step === 'to' || step === 'details'}
        <button
          type="button"
          class="action secondary"
          onclick={goBack}
          disabled={submitting}
        >
          Back
        </button>
        {#if step === 'details'}
          <button
            type="button"
            class="action primary"
            onclick={() => void confirm()}
            disabled={submitting}
          >
            {submitting ? 'Processing…' : 'Confirm operation'}
          </button>
        {/if}
      {:else}
        <button type="button" class="action primary" onclick={reset}>
          New operation
        </button>
        <a class="action secondary" href="/transactions">View transactions</a>
      {/if}
    </div>
  </div>
</section>

<style>
  .operation-screen {
    position: fixed;
    inset: 0;
    z-index: 50;
    overflow-y: auto;
    background: var(--background);
  }

  .operation-screen * {
    box-sizing: border-box;
  }

  .screen-inner {
    display: flex;
    flex-direction: column;
    min-height: 100%;
    max-width: 720px;
    margin: 0 auto;
    padding: 20px;
  }

  .screen-top {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }

  .brand {
    font-size: 1.3rem;
    font-weight: 800;
    letter-spacing: 0.04em;
    color: var(--accent);
  }

  .sub {
    font-size: 0.75rem;
    font-weight: 700;
    letter-spacing: 0.22em;
    text-transform: uppercase;
    color: var(--muted);
  }

  .exit {
    margin-left: auto;
    color: var(--muted);
    font-weight: 600;
  }

  .step {
    margin-top: 40px;
  }

  .step h2 {
    margin: 0 0 10px;
    font-size: 1.1rem;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .hint {
    margin: 12px 0 0;
    color: var(--muted);
    font-size: 0.9rem;
  }

  .summary {
    margin: 4px 0 16px;
    font-size: 1.1rem;
    font-weight: 600;
  }

  .amount-input {
    width: 100%;
    padding: 6px 2px 12px;
    border: 0;
    border-bottom: 3px solid var(--border);
    border-radius: 0;
    background: transparent;
    color: inherit;
    font-size: clamp(2.4rem, 9vw, 3.4rem);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    caret-color: var(--accent);
  }

  .amount-input:focus {
    outline: none;
    border-bottom-color: var(--accent);
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .account-search {
    display: block;
    max-width: 480px;
    margin-top: 16px;
  }

  .account-search input {
    width: 100%;
  }

  .account-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 16px;
  }

  .account-option {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: inherit;
    font-size: 1.05rem;
    text-align: left;
    cursor: pointer;
  }

  .account-option:hover {
    border-color: var(--accent);
  }

  .account-name {
    flex: 1;
    font-weight: 600;
  }

  .account-kind {
    color: var(--muted);
    font-size: 0.85rem;
  }

  .details-fields {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 480px;
  }

  .screen-error {
    margin: 14px 0 0;
    color: var(--error);
    font-weight: 600;
  }

  .approved-icon {
    margin: 0;
    color: var(--accent);
    font-size: 3.2rem;
    font-weight: 800;
    line-height: 1;
  }

  .approved-amount {
    margin: 8px 0 4px;
    font-size: clamp(2rem, 8vw, 2.8rem);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .actions {
    display: flex;
    gap: 12px;
    margin-top: auto;
    padding: 20px 0 calc(6px + env(safe-area-inset-bottom));
  }

  .action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 14px 22px;
    border-radius: 10px;
    font-size: 1.05rem;
    font-weight: 700;
    text-decoration: none;
    cursor: pointer;
  }

  .action.primary {
    flex: 1;
    border-color: var(--accent);
    background: var(--accent);
    color: var(--surface);
  }

  .action.secondary {
    border-color: var(--border);
    background: var(--surface);
    color: inherit;
  }

  .action:focus-visible,
  .account-option:focus-visible {
    outline: 3px solid var(--accent);
    outline-offset: 2px;
  }
</style>
