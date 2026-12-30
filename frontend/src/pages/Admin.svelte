<script lang="ts">
  import { api, errorMessage, type User } from '../lib/api'
  import InventoryKey from '../lib/InventoryKey.svelte'
  import { session } from '../lib/session.svelte'
  import UserRow from '../lib/UserRow.svelte'

  let { user: me }: { user: User } = $props()

  let users = $state<User[] | null>(null)
  let error = $state('')
  let active = $derived(users?.filter((u) => !u.deleted) ?? [])
  let deleted = $derived(users?.filter((u) => u.deleted) ?? [])

  const blank = { username: '', display_name: '', password: '', is_admin: false }
  let added = $state({ ...blank })
  let result = $state({ ok: false, message: '' })

  api.users().then(
    (u) => (users = u),
    (e) => (error = errorMessage(e)),
  )

  function put(changed: User) {
    users = users!.map((u) => (u.id === changed.id ? changed : u))
    if (changed.id === me.id) session.user = changed
  }

  async function add(event: SubmitEvent) {
    event.preventDefault()
    try {
      const user = await api.createUser(added)
      users!.push(user)
      added = { ...blank }
      result = { ok: true, message: `Added ${user.display_name}.` }
    } catch (e) {
      result = { ok: false, message: errorMessage(e) }
    }
  }

  async function restore(id: number) {
    error = ''
    try {
      put(await api.restoreUser(id))
    } catch (e) {
      error = errorMessage(e)
    }
  }
</script>

<main class="narrow">
  <h1>Admin</h1>

  <h2>Inventory key</h2>
  <InventoryKey />

  <h2>Users</h2>
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if users}
    <ul class="list">
      {#each active as u (u.id)}
        <UserRow user={u} self={u.id === me.id} onchange={put} />
      {/each}
    </ul>

    <h2>Add a user</h2>
    <form class="card stack" onsubmit={add}>
      <label class="field">
        <span>Username</span>
        <input bind:value={added.username} required autocomplete="off" autocapitalize="none" />
      </label>
      <label class="field">
        <span>Display name</span>
        <input bind:value={added.display_name} required autocomplete="off" />
      </label>
      <label class="field">
        <span>Starting password (at least 8 characters)</span>
        <input
          type="password"
          bind:value={added.password}
          required
          minlength="8"
          autocomplete="new-password"
        />
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={added.is_admin} />
        Admin: can manage users
      </label>
      {#if result.message}
        <p class={result.ok ? 'muted' : 'error'} role="status">{result.message}</p>
      {/if}
      <button class="primary">Add user</button>
    </form>

    {#if deleted.length}
      <h2>Deleted users</h2>
      <ul class="card stack">
        {#each deleted as u (u.id)}
          <li class="deleted">
            <span>{u.display_name} <span class="muted">{u.username}</span></span>
            <button onclick={() => restore(u.id)}>Restore</button>
          </li>
        {/each}
      </ul>
    {/if}
  {:else if !error}
    <p class="muted">Loading…</p>
  {/if}
</main>

<style>
  .deleted {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    overflow-wrap: anywhere;
  }
</style>
