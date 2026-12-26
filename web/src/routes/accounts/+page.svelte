<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import { t } from '../../lib/i18n/locale.svelte';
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
        error =
          err instanceof Error ? err.message : t('common.loadAccountsError');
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
          err instanceof Error ? err.message : t('accounts.saveError');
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
          err instanceof Error ? err.message : t('accounts.deleteError');
      }
      return;
    }
    if (editingId === id) resetForm();
    confirmDeleteId = null;
    await loadAll();
  }
</script>

<svelte:head>
  <title>{t('accounts.title')}</title>
</svelte:head>

<h1 style="margin-bottom:4px">{t('accounts.heading')}</h1>
<p class="muted" style="margin:0">{t('accounts.hint')}</p>

{#if loading}
  <p>{t('common.loading')}</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <form class="card stack-form" onsubmit={submit}>
    <h2>
      {editingId !== null
        ? t('accounts.editAccount')
        : t('accounts.newAccount')}
    </h2>
    <label>
      {t('common.name')}
      <input
        type="text"
        bind:value={name}
        placeholder={t('accounts.namePlaceholder')}
        required
      />
    </label>
    <label>
      {t('common.kind')}
      <select bind:value={kind}>
        <option value="wallet">{t('kind.wallet')}</option>
        <option value="savings">{t('kind.savings')}</option>
        <option value="external">{t('kind.external')}</option>
        <option value="equity">{t('kind.equity')}</option>
      </select>
    </label>
    {#if kind === 'savings'}
      <label>
        {t('accounts.parentWallet')}
        <select bind:value={parentAccountId} required>
          <option value="">{t('common.chooseWallet')}</option>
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
      {editingId !== null
        ? t('accounts.saveAccount')
        : t('accounts.addAccount')}
    </button>
    {#if editingId !== null}
      <button type="button" onclick={resetForm} disabled={submitting}>
        {t('common.cancel')}
      </button>
    {/if}
  </form>

  {#if actionError}
    <p class="error" role="alert">{actionError}</p>
  {/if}

  {#if accounts.length === 0}
    <p class="muted">{t('accounts.empty')}</p>
  {:else}
    <div class="card flush">
      <table>
        <thead>
          <tr>
            <th>{t('common.account')}</th><th>{t('common.kind')}</th><th>
              {t('common.actions')}
            </th>
          </tr>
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
                    aria-label={expandedWalletIds.has(account.id)
                      ? t('common.hideSavings', { name: account.name })
                      : t('common.showSavings', { name: account.name })}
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
                    {t('common.savingsCount', { count: savingsCount })}
                  </span>{/if}
              </td>
              <td>
                <span class="badge b-{account.kind}">
                  {t(`kind.${account.kind}`)}
                </span>
              </td>
              <td>
                <button type="button" onclick={() => startEdit(account)}>
                  {t('common.edit')}
                </button>
                {#if confirmDeleteId === account.id}
                  <button
                    type="button"
                    class="danger"
                    onclick={() => remove(account.id)}
                  >
                    {t('common.confirmDelete')}
                  </button>
                  <button
                    type="button"
                    onclick={() => (confirmDeleteId = null)}
                  >
                    {t('common.cancel')}
                  </button>
                {:else}
                  <button
                    type="button"
                    onclick={() => (confirmDeleteId = account.id)}
                  >
                    {t('common.delete')}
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
