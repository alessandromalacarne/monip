<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import type { Account, AccountKind } from '../../lib/types';

  let accounts = $state<Account[]>([]);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);
  let loading = $state(true);
  let name = $state('');
  let kind = $state<AccountKind>('wallet');
  let editingId = $state<number | null>(null);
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
    confirmDeleteId = null;
    actionError = null;
  }

  function resetForm() {
    editingId = null;
    name = '';
    kind = 'wallet';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim()) return;
    submitting = true;
    actionError = null;
    try {
      const payload = { name: name.trim(), kind };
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

<h1>Accounts</h1>

{#if loading}
  <p>Loading…</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <form onsubmit={submit}>
    <h2>{editingId !== null ? 'Edit account' : 'New account'}</h2>
    <label>
      Name
      <input type="text" bind:value={name} placeholder="e.g. Wallet" required />
    </label>
    <label>
      Kind
      <select bind:value={kind}>
        <option value="wallet">wallet</option>
        <option value="external">external</option>
        <option value="equity">equity</option>
      </select>
    </label>
    <button type="submit" disabled={submitting || !name.trim()}>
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
    <table>
      <thead>
        <tr><th>Account</th><th>Kind</th><th>Actions</th></tr>
      </thead>
      <tbody>
        {#each accounts as account (account.id)}
          <tr>
            <td>{account.name}</td>
            <td>{account.kind}</td>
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
                <button type="button" onclick={() => (confirmDeleteId = null)}>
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
        {/each}
      </tbody>
    </table>
  {/if}
{/if}

<style>
  .danger {
    border-color: var(--error);
    color: var(--error);
    font-weight: 700;
  }
</style>
