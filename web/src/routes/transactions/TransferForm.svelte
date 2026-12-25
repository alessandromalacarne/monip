<script lang="ts">
  import { todayIso } from '../../lib/date';
  import { centsToDecimalInput, parseToCents } from '../../lib/money';
  import type {
    Account,
    Category,
    NewTransaction,
    Transaction,
  } from '../../lib/types';

  interface Props {
    accounts: Account[];
    categories: Category[];
    initial: Transaction | null;
    onSubmit: (transaction: NewTransaction) => Promise<void>;
    onCancel: () => void;
  }

  let { accounts, categories, initial, onSubmit, onCancel }: Props = $props();

  // svelte-ignore state_referenced_locally
  const fromLeg = initial?.legs.find((leg) => leg.amount_cents < 0);
  // svelte-ignore state_referenced_locally
  const toLeg = initial?.legs.find((leg) => leg.amount_cents > 0);
  // svelte-ignore state_referenced_locally
  const defaultFrom =
    accounts.find((account) => account.kind === 'wallet') ?? accounts[0];
  // svelte-ignore state_referenced_locally
  const defaultTo = accounts.find((account) => account.id !== defaultFrom?.id);

  // svelte-ignore state_referenced_locally
  let amount = $state(
    fromLeg ? centsToDecimalInput(-fromLeg.amount_cents) : '',
  );
  // svelte-ignore state_referenced_locally
  let fromId = $state(fromLeg?.account_id ?? defaultFrom?.id ?? 0);
  // svelte-ignore state_referenced_locally
  let toId = $state(toLeg?.account_id ?? defaultTo?.id ?? 0);
  // svelte-ignore state_referenced_locally
  let description = $state(initial?.description ?? '');
  // svelte-ignore state_referenced_locally
  let date = $state(initial?.date ?? todayIso());
  // svelte-ignore state_referenced_locally
  let categoryId = $state<number | ''>(initial?.category_id ?? '');
  // svelte-ignore state_referenced_locally
  let showDetails = $state(initial !== null);
  let error = $state<string | null>(null);
  let submitting = $state(false);

  const amountCents = $derived(parseToCents(amount));
  const validationError = $derived.by(() => {
    if (amountCents === null) return 'Enter an amount, e.g. 10,00';
    if (amountCents <= 0) return 'Amount must be greater than zero';
    if (fromId === toId) return 'From and to must be different accounts';
    return null;
  });

  const toAccount = $derived(accounts.find((account) => account.id === toId));

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (validationError || amountCents === null) return;
    submitting = true;
    error = null;
    try {
      await onSubmit({
        date,
        description: description.trim() || toAccount?.name || 'Transfer',
        category_id: categoryId === '' ? null : categoryId,
        legs: [
          { account_id: fromId, amount_cents: -amountCents },
          { account_id: toId, amount_cents: amountCents },
        ],
      });
    } catch (err) {
      submitting = false;
      error = err instanceof Error ? err.message : 'Could not save transaction';
    }
  }
</script>

<form class="transfer-form" onsubmit={submit}>
  <h2>{initial ? 'Edit transfer' : 'New transfer'}</h2>

  <div class="sentence">
    <span>Transfer</span>
    <label>
      Amount (BRL)
      <input
        type="text"
        inputmode="decimal"
        placeholder="0,00"
        bind:value={amount}
      />
    </label>
    <label>
      From
      <select bind:value={fromId}>
        {#each accounts as account (account.id)}
          <option value={account.id}>{account.name}</option>
        {/each}
      </select>
    </label>
    <span>to</span>
    <label>
      To
      <select bind:value={toId}>
        {#each accounts as account (account.id)}
          <option value={account.id}>{account.name}</option>
        {/each}
      </select>
    </label>
  </div>

  {#if initial === null}
    <div>
      <button
        type="button"
        onclick={() => (showDetails = !showDetails)}
        aria-expanded={showDetails}
      >
        {showDetails ? 'Hide details' : 'Details'}
      </button>
    </div>
  {/if}

  {#if showDetails}
    <div class="row">
      <label class="grow">
        Description
        <input
          type="text"
          bind:value={description}
          placeholder={toAccount?.name ?? 'Description'}
        />
      </label>
      <label>
        Date
        <input type="date" bind:value={date} required />
      </label>
      <label>
        Category
        <select bind:value={categoryId}>
          <option value="">None</option>
          {#each categories as category (category.id)}
            <option value={category.id}>{category.name}</option>
          {/each}
        </select>
      </label>
    </div>
  {/if}

  {#if validationError}
    <p class="muted" role="status">{validationError}</p>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  <div class="row">
    <button type="submit" disabled={submitting || validationError !== null}>
      {initial ? 'Save transfer' : 'Add transfer'}
    </button>
    <button type="button" onclick={onCancel} disabled={submitting}>
      Cancel
    </button>
  </div>
</form>

<style>
  .transfer-form {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 14px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
    padding: 22px 26px;
    box-shadow: var(--shadow-card);
  }

  .sentence,
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: end;
  }

  .sentence > span {
    padding-bottom: 10px;
    font-weight: 600;
  }

  .grow {
    flex: 1;
  }
</style>
