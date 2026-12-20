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

  const editing = $derived(
    transactions.find((t) => t.id === editingId) ?? null,
  );
  const accountName = $derived(
    new Map(accounts.map((account) => [account.id, account.name])),
  );
  const categoryName = $derived(
    new Map(categories.map((category) => [category.id, category.name])),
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
    };
  }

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

<h1>Transactions</h1>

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
  {:else}
    <p>
      <button type="button" onclick={() => (creating = true)}>
        New transfer
      </button>
    </p>
  {/if}

  {#if transactions.length === 0}
    <p class="muted">No transactions yet.</p>
  {:else}
    {#each transactions as transaction (transaction.id)}
      {@const transfer = transferOf(transaction)}
      <section class="card">
        <div class="transaction-head">
          <span>
            <strong>
              {transfer
                ? `${formatCents(transfer.amount)} · ${transfer.fromName} → ${transfer.toName}`
                : transaction.description}
            </strong>
            <span class="muted">
              {transaction.date} · {transaction.description}{transaction.category_id !==
              null
                ? ` · ${categoryName.get(transaction.category_id) ?? `#${transaction.category_id}`}`
                : ''}
            </span>
          </span>
          <span>
            <button
              type="button"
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
                class="danger"
                onclick={() => remove(transaction.id)}
              >
                Confirm delete
              </button>
              <button type="button" onclick={() => (confirmDeleteId = null)}>
                Cancel
              </button>
            {:else}
              <button
                type="button"
                onclick={() => {
                  editingId = null;
                  creating = false;
                  confirmDeleteId = transaction.id;
                }}
              >
                Delete
              </button>
            {/if}
          </span>
        </div>
      </section>
    {/each}
  {/if}
{/if}

<style>
  .transaction-head {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }

  .danger {
    border-color: var(--error);
    color: var(--error);
    font-weight: 700;
  }
</style>
