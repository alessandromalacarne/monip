<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import TransferForm from './TransferForm.svelte';
  import { api, ApiError } from '../../lib/api';
  import { formatCents } from '../../lib/money';
  import { clearToken } from '../../lib/token';
  import type {
    Account,
    Category,
    NewTransaction,
    Transaction,
  } from '../../lib/types';

  let transactions = $state<Transaction[]>([]);
  let accounts = $state<Account[]>([]);
  let categories = $state<Category[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let creating = $state(false);
  let editingId = $state<number | null>(null);
  let confirmDeleteId = $state<number | null>(null);
  let query = $state('');
  let chip = $state<'all' | 'month' | 'wallets' | 'external'>('all');

  const editing = $derived(
    transactions.find((t) => t.id === editingId) ?? null,
  );
  const accountName = $derived(
    new Map(accounts.map((account) => [account.id, account.name])),
  );
  const categoryName = $derived(
    new Map(categories.map((category) => [category.id, category.name])),
  );
  const accountKind = $derived(
    new Map(accounts.map((account) => [account.id, account.kind])),
  );

  async function handleUnauthorized(err: unknown): Promise<boolean> {
    if (err instanceof ApiError && err.status === 401) {
      clearToken();
      await invalidateAll();
      await goto('/login');
      return true;
    }
    return false;
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      [transactions, accounts, categories] = await Promise.all([
        api.listTransactions(),
        api.listAccounts(),
        api.listCategories(),
      ]);
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        error =
          err instanceof Error ? err.message : 'Could not load transactions';
      }
    } finally {
      loading = false;
    }
  }

  onMount(loadAll);

  function transferOf(transaction: Transaction) {
    const from = transaction.legs.find((leg) => leg.amount_cents < 0);
    const to = transaction.legs.find((leg) => leg.amount_cents > 0);
    if (!from || !to) return null;
    return {
      amount: -from.amount_cents,
      fromName: accountName.get(from.account_id) ?? `#${from.account_id}`,
      toName: accountName.get(to.account_id) ?? `#${to.account_id}`,
      fromKind: accountKind.get(from.account_id) ?? '',
      toKind: accountKind.get(to.account_id) ?? '',
    };
  }

  const monthNames = [
    'Jan',
    'Feb',
    'Mar',
    'Apr',
    'May',
    'Jun',
    'Jul',
    'Aug',
    'Sep',
    'Oct',
    'Nov',
    'Dec',
  ];
  const latestMonthKey = $derived(
    transactions.length > 0
      ? [...transactions]
          .sort((a, b) => b.date.localeCompare(a.date))[0]
          .date.slice(0, 7)
      : '',
  );
  const monthLabel = $derived(
    latestMonthKey
      ? `${monthNames[Number(latestMonthKey.slice(5, 7)) - 1]} ${latestMonthKey.slice(0, 4)}`
      : '',
  );
  const visibleTransactions = $derived(
    transactions.filter((transaction) => {
      const transfer = transferOf(transaction);
      if (chip === 'month' && !transaction.date.startsWith(latestMonthKey))
        return false;
      if (
        chip === 'wallets' &&
        transfer?.fromKind !== 'wallet' &&
        transfer?.toKind !== 'wallet'
      )
        return false;
      if (
        chip === 'external' &&
        transfer?.fromKind !== 'external' &&
        transfer?.toKind !== 'external'
      )
        return false;
      const q = query.trim().toLowerCase();
      if (!q) return true;
      const haystack = [
        transaction.description,
        transfer?.fromName ?? '',
        transfer?.toName ?? '',
        transaction.category_id !== null
          ? (categoryName.get(transaction.category_id) ?? '')
          : '',
      ]
        .join(' ')
        .toLowerCase();
      return haystack.includes(q);
    }),
  );

  async function save(transaction: NewTransaction) {
    try {
      if (editingId !== null) {
        await api.updateTransaction(editingId, transaction);
      } else {
        await api.createTransaction(transaction);
      }
    } catch (err) {
      if (await handleUnauthorized(err)) return;
      throw err;
    }
    creating = false;
    editingId = null;
    await loadAll();
  }

  async function remove(id: number) {
    try {
      await api.deleteTransaction(id);
    } catch (err) {
      if (await handleUnauthorized(err)) return;
      error =
        err instanceof Error ? err.message : 'Could not delete transaction';
      return;
    }
    confirmDeleteId = null;
    if (editingId === id) editingId = null;
    await loadAll();
  }
</script>

<svelte:head>
  <title>Monip — transactions</title>
</svelte:head>

<div class="page-head">
  <div>
    <h1 style="margin-bottom:4px">Transactions</h1>
    <p class="muted" style="margin:0">
      Double-entry transfers — two balanced legs on different accounts.
    </p>
  </div>
  {#if !loading && !error && accounts.length >= 2 && !creating && !editing}
    <button class="btn-primary" type="button" onclick={() => (creating = true)}>
      + New transfer
    </button>
  {/if}
</div>

{#if loading}
  <p>Loading…</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  {#if accounts.length < 2}
    <p class="muted">
      Add at least two accounts on the <a href="/accounts">Accounts page</a> first,
      then transfers can be entered here.
    </p>
  {:else if creating || editing}
    {#key editingId ?? 'new'}
      <TransferForm
        {accounts}
        {categories}
        initial={editing}
        onSubmit={save}
        onCancel={() => {
          creating = false;
          editingId = null;
        }}
      />
    {/key}
  {/if}

  {#if transactions.length === 0}
    <p class="muted">No transactions yet.</p>
  {:else}
    <div class="filters">
      <button
        type="button"
        class="chip"
        aria-pressed={chip === 'all'}
        onclick={() => (chip = 'all')}
      >
        All ({transactions.length})
      </button>
      {#if monthLabel}
        <button
          type="button"
          class="chip"
          aria-pressed={chip === 'month'}
          onclick={() => (chip = 'month')}
        >
          {monthLabel}
        </button>
      {/if}
      <button
        type="button"
        class="chip"
        aria-pressed={chip === 'wallets'}
        onclick={() => (chip = 'wallets')}
      >
        Wallets
      </button>
      <button
        type="button"
        class="chip"
        aria-pressed={chip === 'external'}
        onclick={() => (chip = 'external')}
      >
        External
      </button>
      <label class="search-input">
        <span class="visually-hidden">Search transactions</span>
        <input
          type="search"
          bind:value={query}
          placeholder="Search description or account…"
          autocomplete="off"
        />
      </label>
    </div>
    {#if visibleTransactions.length === 0}
      <p class="muted">No transactions match your filters.</p>
    {:else}
      <div class="card flush">
        <div style="overflow-x:auto">
          <table>
            <thead>
              <tr>
                <th>Date</th><th>Route</th><th>Description</th><th>
                  Category
                </th><th class="num">Amount</th><th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleTransactions as transaction (transaction.id)}
                {@const transfer = transferOf(transaction)}
                <tr>
                  <td class="nowrap">{transaction.date}</td>
                  <td>
                    {transfer
                      ? `${transfer.fromName} → ${transfer.toName}`
                      : '—'}
                  </td>
                  <td>{transaction.description}</td>
                  <td>
                    {transaction.category_id !== null
                      ? (categoryName.get(transaction.category_id) ??
                        `#${transaction.category_id}`)
                      : '—'}
                  </td>
                  <td
                    class="num{transfer?.toKind === 'wallet' &&
                    transfer?.fromKind !== 'wallet'
                      ? ' pos'
                      : ''}"
                  >
                    {transfer
                      ? `${transfer.toKind === 'wallet' && transfer.fromKind !== 'wallet' ? '+' : ''}${formatCents(transfer.amount)}`
                      : '—'}
                  </td>
                  <td>
                    <div class="tx-actions">
                      <button
                        type="button"
                        class="btn-sm"
                        onclick={() => {
                          creating = false;
                          editingId = transaction.id;
                          confirmDeleteId = null;
                        }}
                      >
                        Edit
                      </button>
                      {#if confirmDeleteId === transaction.id}
                        <button
                          type="button"
                          class="btn-sm danger"
                          onclick={() => remove(transaction.id)}
                        >
                          Confirm delete
                        </button>
                        <button
                          type="button"
                          class="btn-sm"
                          onclick={() => (confirmDeleteId = null)}
                        >
                          Cancel
                        </button>
                      {:else}
                        <button
                          type="button"
                          class="btn-sm"
                          onclick={() => {
                            editingId = null;
                            creating = false;
                            confirmDeleteId = transaction.id;
                          }}
                        >
                          Delete
                        </button>
                      {/if}
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
    {/if}
  {/if}
{/if}

<style>
  .tx-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .danger {
    border-color: var(--error);
    color: var(--error);
    font-weight: 700;
  }
</style>
