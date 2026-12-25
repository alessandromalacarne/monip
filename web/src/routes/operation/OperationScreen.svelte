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
      <span class="brand">
        <span class="logo-badge" aria-hidden="true">m</span>
        <span>Operation</span>
      </span>
      <a class="exit" href="/" aria-label="Exit">
        <span aria-hidden="true">Esc · </span>Exit
      </a>
    </div>

    <div class="dots" aria-hidden="true">
      <span class:on={step === 'amount'}></span>
      <span class:on={step === 'from'}></span>
      <span class:on={step === 'to'}></span>
      <span class:on={step === 'details' || step === 'approved'}></span>
    </div>

    {#if step === 'amount'}
      <div class="step">
        <p class="step-count">Step 1 of 4 · Amount</p>
        <h2>Amount</h2>
        <p class="step-desc">Enter transfer amount</p>
        <label class="amount-label">
          <span class="visually-hidden">Amount</span>
          <span class="amount-well">
            <span class="amount-prefix" aria-hidden="true">R$</span>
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
          </span>
        </label>
        <p class="hint">
          Type the amount — digits build the cents (1250 → R$ 12,50) — then
          press Enter or Continue.
        </p>
        <div class="key-hints" aria-hidden="true">
          <span><kbd>0–9</kbd> cents</span>
          <span><kbd>⌫</kbd> undo</span>
          <span><kbd>Enter</kbd> continue</span>
          <span><kbd>Esc</kbd> clear</span>
        </div>
        <div class="keypad" aria-label="Amount keypad">
          {#each [1, 2, 3, 4, 5, 6, 7, 8, 9] as digit (digit)}
            <button
              type="button"
              class="pad-key"
              onclick={() => pressDigit(digit)}
              disabled={submitting}
            >
              {digit}
            </button>
          {/each}
          <button
            type="button"
            class="pad-key fn"
            onclick={clearAmount}
            disabled={submitting || cents === 0}
          >
            C
          </button>
          <button
            type="button"
            class="pad-key"
            onclick={() => pressDigit(0)}
            disabled={submitting}
          >
            0
          </button>
          <button
            type="button"
            class="pad-key fn"
            onclick={pressBackspace}
            disabled={submitting || cents === 0}
          >
            ⌫
          </button>
        </div>
      </div>
    {:else if step === 'from'}
      <div class="step">
        <p class="step-count">Step 2 of 4 · From</p>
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
        <p class="step-count">Step 3 of 4 · To</p>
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
        <p class="step-count">Step 4 of 4 · Details</p>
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
        <p class="step-count">Completed</p>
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
    padding: 24px;
  }

  .screen-top {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }

  .brand {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 17px;
    font-weight: 800;
    letter-spacing: -0.02em;
    color: var(--ink);
  }

  .brand .logo-badge {
    margin-right: 0;
  }

  .exit {
    margin-left: auto;
    padding: 6px 12px;
    border: 1px solid var(--input-border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--ink);
    font-size: 0.75rem;
    font-weight: 600;
    text-decoration: none;
  }

  .dots {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-top: 28px;
  }

  .dots span {
    width: 8px;
    height: 8px;
    border-radius: 999px;
    background: var(--head-border);
  }

  .dots span.on {
    width: 24px;
    background: var(--accent);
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
    padding: 18px 22px;
    border: 2px solid var(--accent);
    border-radius: 18px;
    background: var(--field-bg);
    color: inherit;
    font-size: clamp(2.4rem, 9vw, 3.4rem);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    caret-color: var(--accent);
    text-align: right;
  }

  .amount-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .step-count {
    margin: 0 0 6px;
    font-size: 0.75rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
  }

  .key-hints {
    display: none;
  }

  .key-hints kbd {
    padding: 2px 7px;
    border: 1px solid #cbd5e1;
    border-bottom-width: 2px;
    border-radius: 5px;
    font-weight: 700;
    font-size: 0.6875rem;
    background: var(--surface);
    font-family: ui-monospace, monospace;
    font-size: 0.75rem;
    color: inherit;
  }

  .step-desc {
    margin: 0 0 14px;
    color: var(--muted);
    font-size: 1rem;
  }

  .amount-well {
    position: relative;
    display: block;
  }

  .amount-prefix {
    position: absolute;
    left: 22px;
    top: 50%;
    transform: translateY(-50%);
    font-size: clamp(1.4rem, 5vw, 2rem);
    font-weight: 700;
    color: var(--muted);
    pointer-events: none;
  }

  .amount-well .amount-input {
    padding-left: 76px;
  }

  .keypad {
    display: none;
  }

  @media (max-width: 759px) {
    .keypad {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
      gap: 10px;
      margin-top: 20px;
    }

    .pad-key {
      height: 56px;
      border: 1px solid var(--border);
      border-radius: 16px;
      background: var(--surface);
      font-size: 1.375rem;
      font-weight: 600;
      cursor: pointer;
    }

    .pad-key:active {
      border-color: var(--accent);
    }

    .pad-key.fn {
      background: var(--field-bg);
      color: var(--muted);
      font-size: 1rem;
    }
  }

  @media (min-width: 760px) {
    .screen-inner {
      min-height: auto;
      max-width: 660px;
      margin: 40px auto;
      padding: 48px 52px;
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: 24px;
      box-shadow:
        0 4px 12px rgba(15, 23, 42, 0.04),
        0 16px 40px rgba(15, 118, 110, 0.07);
    }

    .step {
      margin-top: 22px;
    }

    .key-hints {
      display: flex;
      flex-wrap: wrap;
      gap: 8px 18px;
      margin-top: 16px;
      color: var(--muted);
      font-size: 0.85rem;
    }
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
    padding: 18px;
    border: 1px solid var(--border);
    border-radius: 16px;
    background: var(--surface);
    box-shadow: var(--shadow-pop);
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
    border-radius: var(--radius-control);
    font-size: 1.05rem;
    font-weight: 700;
    text-decoration: none;
    cursor: pointer;
  }

  .action.primary {
    flex: 1;
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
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
