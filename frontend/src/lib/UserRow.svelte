<script lang="ts">
  import { api, errorMessage, type User } from './api'
  import Field from './Field.svelte'
  import Outcome from './Outcome.svelte'

  /** One user, expandable to edit. */
  interface Props {
    user: User
    /** Whether this is the admin looking at the page. */
    self: boolean
    onchange: (user: User) => void
  }
  let { user, self, onchange }: Props = $props()

  let password = $state('')
  let result = $state({ ok: false, message: '' })

  const save = async (changes: Parameters<typeof api.updateUser>[1]) =>
    onchange(await api.updateUser(user.id, changes))

  async function attempt(action: () => Promise<unknown>, message: string) {
    // Cleared first, so a repeated message is seen to be new.
    result = { ok: false, message: '' }
    try {
      await action()
      result = { ok: true, message }
    } catch (e) {
      result = { ok: false, message: errorMessage(e) }
    }
  }

  function setAdmin(event: Event & { currentTarget: HTMLInputElement }) {
    const box = event.currentTarget
    const is_admin = box.checked
    void attempt(() => save({ is_admin }), is_admin ? 'Now an admin.' : 'No longer an admin.').then(
      () => (box.checked = user.is_admin), // undoes the tick if it failed
    )
  }

  // The server checks the length, so that a problem is explained on the page
  // rather than in a browser pop-up that soon disappears.
  function setPassword(event: SubmitEvent) {
    event.preventDefault()
    void attempt(async () => {
      await save({ password })
      password = ''
    }, 'Password set. They need to log in again.')
  }

  function remove() {
    if (!confirm(`Delete ${user.display_name}? They won't be able to log in.`)) return
    void attempt(async () => onchange(await api.deleteUser(user.id)), '')
  }
</script>

<li>
  <details class="card">
    <summary>
      <strong>{user.display_name}</strong>
      <span class="muted">{user.username}{self ? ' (you)' : ''}</span>
      {#if user.is_admin}<span class="admin">Admin</span>{/if}
    </summary>
    <div class="stack">
      <Field label="Username" value={user.username} onsave={(username) => save({ username })} />
      <Field
        label="Display name"
        value={user.display_name}
        onsave={(display_name) => save({ display_name })}
      />
      <label class="check">
        <input type="checkbox" checked={user.is_admin} disabled={self} onchange={setAdmin} />
        Admin: can manage users
      </label>
      {#if self}
        <p class="muted">
          You can't remove your own admin access or delete yourself. Change your password on the
          Account page.
        </p>
      {:else}
        <form class="password" onsubmit={setPassword}>
          <label class="field">
            <span>New password (at least 8 characters)</span>
            <input
              type="password"
              bind:value={password}
              autocomplete="new-password"
            />
          </label>
          <button>Set password</button>
        </form>
      {/if}
      <Outcome {result} />
      {#if !self}<button class="danger" onclick={remove}>Delete user</button>{/if}
    </div>
  </details>
</li>

<style>
  summary {
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  .stack {
    margin-top: 1rem;
  }
  .admin {
    padding: 0.1rem 0.5rem;
    border: 1px solid var(--accent);
    border-radius: 1rem;
    color: var(--accent);
    font-size: 0.8125rem;
  }
  .password {
    display: grid;
    gap: 0.5rem;
  }
</style>
