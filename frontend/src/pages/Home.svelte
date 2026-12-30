<script module lang="ts">
  // Outlives the page, so coming back from a package keeps the search.
  const nothing = { text: '', from: '', to: '' }
  let search = $state({ ...nothing })
  let status = $state<{ filter: 'all' | Package['status']; mine: boolean }>({
    filter: 'all',
    mine: false,
  })
</script>

<script lang="ts">
  import { api, errorMessage, type Package, type User } from '../lib/api'
  import { formatDate, today } from '../lib/dates'
  import { locations, rememberLocations } from '../lib/locations.svelte'
  import { follow, navigate } from '../lib/router.svelte'
  import PackageBadge from '../lib/PackageBadge.svelte'
  import { matches } from '../lib/search'

  let { user }: { user: User } = $props()

  let packages = $state<Package[] | null>(null)
  let error = $state('')
  let creating = $state(false)
  const filters = [
    ['all', 'All'],
    ['pending', 'Pending'],
    ['closed', 'Confirmed'],
  ] as const
  let searching = $derived(search.text.trim() !== '' || search.from !== '' || search.to !== '')
  let shown = $derived(
    packages?.filter(
      (p) =>
        (status.filter === 'all' || p.status === status.filter) &&
        (!status.mine || p.created_by_id === user.id) &&
        matches(search.text, [p.reference, p.reference_number, p.source, p.destination]) &&
        (!search.from || p.package_date >= search.from) &&
        (!search.to || p.package_date <= search.to),
    ) ?? [],
  )

  api.packages().then(
    (p) => (packages = p),
    (e) => (error = errorMessage(e)),
  )

  let exporting = $state(false)

  /** Downloads the packages in the list, so searching also narrows the export. */
  async function exportShown() {
    exporting = true
    error = ''
    try {
      const url = URL.createObjectURL(await api.exportPackages(shown.map((p) => p.id)))
      const link = document.createElement('a')
      link.href = url
      link.download = `bowl-packages-${today()}.xlsx`
      link.click()
      // Some browsers read the file only after the click has returned.
      setTimeout(() => URL.revokeObjectURL(url), 60_000)
    } catch (e) {
      error = errorMessage(e)
    } finally {
      exporting = false
    }
  }

  async function create() {
    creating = true
    error = ''
    try {
      const created = await api.createPackage({ ...locations, package_date: today() })
      navigate(`/packages/${created.id}`)
    } catch (e) {
      error = errorMessage(e)
      creating = false
    }
  }
</script>

<main>
  <section class="card stack">
    <div class="fields">
      <label class="field">
        <span>Source location</span>
        <input
          placeholder="Where are bowls coming from?"
          autocomplete="off"
          bind:value={locations.source}
          oninput={rememberLocations}
        />
      </label>
      <label class="field">
        <span>Destination location</span>
        <input
          placeholder="Where are bowls going?"
          autocomplete="off"
          bind:value={locations.destination}
          oninput={rememberLocations}
        />
      </label>
    </div>
    <button class="primary" onclick={create} disabled={creating || !locations.source.trim()}>
      New package
    </button>
    {#if !locations.source.trim()}
      <p class="muted">Set a source location to start a package.</p>
    {/if}
  </section>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <div class="heading">
    <h1>Packages</h1>
    <div class="filter" role="group" aria-label="Show packages">
      {#each filters as [value, name] (value)}
        <button aria-pressed={status.filter === value} onclick={() => (status.filter = value)}>{name}</button>
      {/each}
    </div>
    <label class="check">
      <input type="checkbox" bind:checked={status.mine} />
      Only my packages
    </label>
  </div>

  <div class="search">
    <label class="field text">
      <span>Search</span>
      <input
        type="search"
        placeholder="Package or reference number, location…"
        bind:value={search.text}
      />
    </label>
    <label class="field">
      <span>From date</span>
      <input type="date" bind:value={search.from} max={search.to || undefined} />
    </label>
    <label class="field">
      <span>To date</span>
      <input type="date" bind:value={search.to} min={search.from || undefined} />
    </label>
    {#if searching}
      <button class="text" onclick={() => Object.assign(search, nothing)}>Clear search</button>
    {/if}
  </div>

  {#if packages}
    <div class="heading">
      <span class="muted" role="status">
        {shown.length}
        {shown.length === 1 ? 'package' : 'packages'}
      </span>
      <button onclick={exportShown} disabled={exporting || !shown.length}>
        {exporting ? 'Exporting…' : 'Export to Excel'}
      </button>
    </div>
    <ul class="list">
      {#each shown as p (p.id)}
        <li>
          <a class="card entry" href="/packages/{p.id}" onclick={follow}>
            <span>
              <strong>{p.reference}</strong>
              <PackageBadge status={p.status} />
            </span>
            <span class="muted">{formatDate(p.package_date)}</span>
            <span>{p.source} → {p.destination || 'No destination yet'}</span>
            <span class="muted">{p.verified_count} of {p.bowl_count} verified</span>
            {#if p.reference_number}
              <span class="muted">Reference: {p.reference_number}</span>
            {/if}
          </a>
        </li>
      {:else}
        <li class="muted">
          {#if searching}
            No packages match your search.
          {:else if status.mine}
            You have no {{ all: '', pending: 'pending ', closed: 'confirmed ' }[status.filter]}packages.
          {:else}
            {{ all: 'No packages yet.', pending: 'No pending packages.', closed: 'No confirmed packages.' }[
              status.filter
            ]}
          {/if}
        </li>
      {/each}
    </ul>
  {:else if !error}
    <p class="muted">Loading…</p>
  {/if}
</main>

<style>
  .heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .filter {
    display: flex;
    gap: 0.25rem;
  }
  .filter [aria-pressed='true'] {
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }
  .search {
    display: grid;
    /* The dates sit side by side when there is room for both, and are stacked
       otherwise. The 40% stops a third column from forming. */
    grid-template-columns: repeat(auto-fit, minmax(min(100%, max(10rem, 40%)), 1fr));
    gap: 0.75rem;
  }
  .search .text {
    grid-column: 1 / -1;
  }
</style>
