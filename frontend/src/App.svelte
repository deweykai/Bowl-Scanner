<script lang="ts">
  import { api, errorMessage } from './lib/api'
  import Header from './lib/Header.svelte'
  import { follow, navigate, route } from './lib/router.svelte'
  import { session } from './lib/session.svelte'
  import Account from './pages/Account.svelte'
  import Bowls from './pages/Bowls.svelte'
  import Home from './pages/Home.svelte'
  import Login from './pages/Login.svelte'
  import Package from './pages/Package.svelte'
  import Admin from './pages/Admin.svelte'

  let loading = $state(true)
  let setup = $state(false)
  let error = $state('')
  let packageId = $derived(Number(/^\/packages\/(\d+)$/.exec(route.path)?.[1] ?? 0))

  api
    .session()
    .then(
      (s) => {
        session.user = s.user
        setup = s.setup_required
      },
      (e) => (error = errorMessage(e)),
    )
    .finally(() => (loading = false))

  async function logout() {
    try {
      await api.logout()
      session.user = null
      navigate('/')
    } catch (e) {
      alert(errorMessage(e))
    }
  }
</script>

{#if loading}
  <main><p class="muted">Loading…</p></main>
{:else if error}
  <main>
    <p class="error" role="alert">{error}</p>
    <button onclick={() => location.reload()}>Try again</button>
  </main>
{:else if !session.user}
  <Login {setup} onsetup={() => (setup = false)} />
{:else}
  <Header user={session.user} onlogout={logout} />
  {#if packageId}
    {#key packageId}<Package id={packageId} user={session.user} />{/key}
  {:else if route.path === '/bowls'}
    <Bowls />
  {:else if route.path === '/admin' && session.user.is_admin}
    <Admin user={session.user} />
  {:else if route.path === '/account'}
    <Account user={session.user} />
  {:else if route.path === '/'}
    <Home user={session.user} />
  {:else}
    <main>
      <h1>Page not found</h1>
      <a href="/" onclick={follow}>Go to packages</a>
    </main>
  {/if}
{/if}
