<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import type { Account, AccountKind } from '../../lib/types';

  let accounts = $state<Account[]>([]);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);
  let loading = $state(true);
  let name = $state('');
  let kind = $state<AccountKind>('wallet');
  let parentAccountId = $state('');
  let editingId = $state<number | null>(null);

  const wallets = $derived(
    accounts.filter(
      (account) => account.kind === 'wallet' && account.id !== editingId,
    ),
  );
  const topLevelAccounts = $derived(
    accounts.filter((account) => account.kind !== 'savings'),
  );
  const savingsByParent = $derived.by(() => {
    const grouped = new SvelteMap<number, Account[]>();
    for (const account of accounts) {
      if (account.kind === 'savings' && account.parent_account_id !== null) {
        const siblings = grouped.get(account.parent_account_id) ?? [];
        siblings.push(account);
        grouped.set(account.parent_account_id, siblings);
      }
    }
    return grouped;
  });
  const expandedWalletIds = new SvelteSet<number>();

  function toggleWallet(id: number) {
    if (expandedWalletIds.has(id)) {
      expandedWalletIds.delete(id);
    } else {
      expandedWalletIds.add(id);
    }
  }
  let confirmDeleteId = $state<number | null>(null);
  let submitting = $state(false);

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
      accounts = await api.listAccounts();
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        error = err instanceof Error ? err.message : 'Could not load accounts';
      }
    } finally {
      loading = false;
    }
  }

  onMount(loadAll);

  function startEdit(account: Account) {
    editingId = account.id;
    name = account.name;
    kind = account.kind;
    parentAccountId =
      account.parent_account_id !== null
        ? String(account.parent_account_id)
        : '';
    confirmDeleteId = null;
    actionError = null;
  }

  function resetForm() {
    editingId = null;
    name = '';
    kind = 'wallet';
    parentAccountId = '';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim()) return;
    submitting = true;
    actionError = null;
    try {
      const payload = {
        name: name.trim(),
        kind,
        parent_account_id: kind === 'savings' ? Number(parentAccountId) : null,
      };
      if (editingId !== null) {
        await api.updateAccount(editingId, payload);
      } else {
        await api.createAccount(payload);
      }
    } catch (err) {
      submitting = false;
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not save account';
      }
      return;
    }
    submitting = false;
    resetForm();
    await loadAll();
  }

  async function remove(id: number) {
    actionError = null;
    try {
      await api.deleteAccount(id);
    } catch (err) {
      confirmDeleteId = null;
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not delete account';
      }
      return;
    }
    if (editingId === id) resetForm();
    confirmDeleteId = null;
    await loadAll();
  }
</script>

<svelte:head>
  <title>Monip — accounts</title>
</svelte:head>

<h1 style="margin-bottom:4px">Accounts</h1>
<p class="muted" style="margin:0">In-use accounts cannot be deleted.</p>

{#if loading}
  <p>Loading…</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <form class="card stack-form" onsubmit={submit}>
    <h2>{editingId !== null ? 'Edit account' : 'New account'}</h2>
    <label>
      Name
      <input type="text" bind:value={name} placeholder="e.g. Wallet" required />
    </label>
    <label>
      Kind
      <select bind:value={kind}>
        <option value="wallet">wallet</option>
        <option value="savings">savings</option>
        <option value="external">external</option>
        <option value="equity">equity</option>
      </select>
    </label>
    {#if kind === 'savings'}
      <label>
        Parent wallet
        <select bind:value={parentAccountId} required>
          <option value="">Choose a wallet…</option>
          {#each wallets as account (account.id)}
            <option value={String(account.id)}>{account.name}</option>
          {/each}
        </select>
      </label>
    {/if}
    <button
      type="submit"
      disabled={submitting ||
        !name.trim() ||
        (kind === 'savings' && parentAccountId === '')}
    >
      {editingId !== null ? 'Save account' : 'Add account'}
    </button>
    {#if editingId !== null}
      <button type="button" onclick={resetForm} disabled={submitting}>
        Cancel
      </button>
    {/if}
  </form>

  {#if actionError}
    <p class="error" role="alert">{actionError}</p>
  {/if}

  {#if accounts.length === 0}
    <p class="muted">No accounts yet. Add your first account above.</p>
  {:else}
    <div class="card flush">
      <table>
        <thead>
          <tr><th>Account</th><th>Kind</th><th>Actions</th></tr>
        </thead>
        <tbody>
          {#snippet accountRow(
            account: Account,
            nested: boolean,
            savingsCount: number,
          )}
            <tr class:tree-child={nested}>
              <td>
                {#if savingsCount > 0}
                  <button
                    type="button"
                    class="tree-toggle"
                    aria-expanded={expandedWalletIds.has(account.id)}
                    aria-label="{expandedWalletIds.has(account.id)
                      ? 'Hide'
                      : 'Show'} savings for {account.name}"
                    onclick={() => toggleWallet(account.id)}
                  >
                    <span
                      class="tree-chevron"
                      class:open={expandedWalletIds.has(account.id)}
                    >
                      ›
                    </span>
                  </button>
                {:else if !nested}
                  <span class="tree-spacer" aria-hidden="true"></span>
                {/if}{account.name}{#if savingsCount > 0}<span
                    class="tree-count"
                  >
                    · {savingsCount} savings
                  </span>{/if}
              </td>
              <td>
                <span class="badge b-{account.kind}">{account.kind}</span>
              </td>
              <td>
                <button type="button" onclick={() => startEdit(account)}>
                  Edit
                </button>
                {#if confirmDeleteId === account.id}
                  <button
                    type="button"
                    class="danger"
                    onclick={() => remove(account.id)}
                  >
                    Confirm delete
                  </button>
                  <button
                    type="button"
                    onclick={() => (confirmDeleteId = null)}
                  >
                    Cancel
                  </button>
                {:else}
                  <button
                    type="button"
                    onclick={() => (confirmDeleteId = account.id)}
                  >
                    Delete
                  </button>
                {/if}
              </td>
            </tr>
          {/snippet}
          {#each topLevelAccounts as account (account.id)}
            {@const savings = savingsByParent.get(account.id) ?? []}
            {@render accountRow(account, false, savings.length)}
            {#if expandedWalletIds.has(account.id)}
              {#each savings as savingsAccount (savingsAccount.id)}
                {@render accountRow(savingsAccount, true, 0)}
              {/each}
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
{/if}

<style>
  .stack-form {
    flex-direction: column;
    align-items: stretch;
  }

  .danger {
    border-color: var(--error);
    color: var(--error);
    font-weight: 700;
  }
</style>
