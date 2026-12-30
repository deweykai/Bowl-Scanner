<script module lang="ts">
  // Outlives the page, so coming back from a package keeps the search.
  let search = $state({ text: '' })
</script>

<script lang="ts">
  import { api, bowlName, errorMessage, type BowlListing } from '../lib/api'
  import { formatDate } from '../lib/dates'
  import { follow } from '../lib/router.svelte'
  import { matches } from '../lib/search'
  import StatusMark from '../lib/StatusMark.svelte'

  let bowls = $state.raw<BowlListing[] | null>(null)
  let error = $state('')
  let shown = $derived(
    bowls?.filter((b) =>
      matches(search.text, [
        b.serial,
        b.size,
        b.alchemy,
        b.note,
        b.previous_location,
        b.package_reference,
        b.source,
        b.destination,
      ]),
    ) ?? [],
  )

  api.bowls().then(
    (b) => (bowls = b),
    (e) => (error = errorMessage(e)),
  )
</script>

<main>
  <h1>Bowls</h1>
  <label class="field">
    <span>Search</span>
    <input
      type="search"
      placeholder="Serial number, size, alchemy, location…"
      bind:value={search.text}
    />
  </label>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if bowls}
    <p class="muted" role="status">{shown.length} of {bowls.length} bowl entries</p>
    <ul class="list">
      {#each shown as b (b.id)}
        <li>
          <a class="card entry" href="/packages/{b.package_id}#bowl-{b.id}" onclick={follow}>
            <strong class="name">{bowlName(b)}</strong>
            <span class="state"><StatusMark status={b.status} /></span>
            <span class="muted">
              <span class="reference">{b.package_reference}</span>
              {b.source} → {b.destination || 'No destination yet'}
            </span>
            <span class="muted">{formatDate(b.package_date)}</span>
          </a>
        </li>
      {:else}
        <li class="muted">{bowls.length ? 'No bowls match your search.' : 'No bowls yet.'}</li>
      {/each}
    </ul>
  {:else if !error}
    <p class="muted">Loading…</p>
  {/if}
</main>

<style>
  .reference {
    color: var(--accent);
    text-decoration: underline;
  }
  /* On phones the status goes under the name, leaving the name more room. */
  @media (max-width: 36rem) {
    .name,
    .state {
      grid-column: 1 / -1;
    }
  }
</style>
