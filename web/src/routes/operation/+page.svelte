<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import OperationScreen from './OperationScreen.svelte';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import { t } from '../../lib/i18n/locale.svelte';
  import type { Account, Category, NewTransaction } from '../../lib/types';

  let accounts = $state<Account[]>([]);
  let categories = $state<Category[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(true);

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
      [accounts, categories] = await Promise.all([
        api.listAccounts(),
        api.listCategories(),
      ]);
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

  async function save(transaction: NewTransaction): Promise<boolean> {
    try {
      await api.createTransaction(transaction);
      return true;
    } catch (err) {
      // Handled 401 (token cleared, redirecting to login): report "not
      // saved" instead of resolving as success, so the screen does not
      // advance to Approved for a transfer that never happened.
      if (await handleUnauthorized(err)) return false;
      throw err;
    }
  }
</script>

<svelte:head>
  <title>{t('operation.title')}</title>
</svelte:head>

<h1>{t('operation.heading')}</h1>

{#if loading}
  <p>{t('common.loading')}</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else if accounts.length < 2}
  <p class="muted">
    {t('operation.needAccountsBefore')}
    <a href="/accounts">{t('common.accountsPage')}</a>
    {t('operation.needAccountsAfter')}
  </p>
{:else}
  <OperationScreen {accounts} {categories} onSubmit={save} />
{/if}
