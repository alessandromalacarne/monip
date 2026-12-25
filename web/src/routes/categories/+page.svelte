<script lang="ts">
  import { goto, invalidateAll } from '$app/navigation';
  import { onMount } from 'svelte';
  import { api, ApiError } from '../../lib/api';
  import { clearToken } from '../../lib/token';
  import type { Category } from '../../lib/types';

  let categories = $state<Category[]>([]);
  let error = $state<string | null>(null);
  let actionError = $state<string | null>(null);
  let loading = $state(true);
  let name = $state('');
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
      categories = await api.listCategories();
    } catch (err) {
      if (!(await handleUnauthorized(err))) {
        error =
          err instanceof Error ? err.message : 'Could not load categories';
      }
    } finally {
      loading = false;
    }
  }

  onMount(loadAll);

  function startEdit(category: Category) {
    editingId = category.id;
    name = category.name;
    confirmDeleteId = null;
    actionError = null;
  }

  function resetForm() {
    editingId = null;
    name = '';
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim()) return;
    submitting = true;
    actionError = null;
    try {
      const payload = { name: name.trim() };
      if (editingId !== null) {
        await api.updateCategory(editingId, payload);
      } else {
        await api.createCategory(payload);
      }
    } catch (err) {
      submitting = false;
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not save category';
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
      await api.deleteCategory(id);
    } catch (err) {
      confirmDeleteId = null;
      if (!(await handleUnauthorized(err))) {
        actionError =
          err instanceof Error ? err.message : 'Could not delete category';
      }
      return;
    }
    if (editingId === id) resetForm();
    confirmDeleteId = null;
    await loadAll();
  }
</script>

<svelte:head>
  <title>Monip — categories</title>
</svelte:head>

<h1 style="margin-bottom:4px">Categories</h1>
<p class="muted" style="margin:0">
  Delete clears a category from its transactions.
</p>

{#if loading}
  <p>Loading…</p>
{:else if error}
  <p class="error" role="alert">{error}</p>
{:else}
  <form class="card stack-form" onsubmit={submit}>
    <h2>{editingId !== null ? 'Edit category' : 'New category'}</h2>
    <label>
      Name
      <input type="text" bind:value={name} placeholder="e.g. Food" required />
    </label>
    <button type="submit" disabled={submitting || !name.trim()}>
      {editingId !== null ? 'Save category' : 'Add category'}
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

  {#if categories.length === 0}
    <p class="muted">No categories yet. Add your first category above.</p>
  {:else}
    <div class="card flush">
      <table>
        <thead>
          <tr><th>Category</th><th>Actions</th></tr>
        </thead>
        <tbody>
          {#each categories as category (category.id)}
            <tr>
              <td>{category.name}</td>
              <td>
                <button type="button" onclick={() => startEdit(category)}>
                  Edit
                </button>
                {#if confirmDeleteId === category.id}
                  <button
                    type="button"
                    class="danger"
                    onclick={() => remove(category.id)}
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
                    onclick={() => (confirmDeleteId = category.id)}
                  >
                    Delete
                  </button>
                {/if}
              </td>
            </tr>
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
