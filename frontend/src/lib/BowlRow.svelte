<script lang="ts">
  import { bowlName, photoUrl, productUrl, type Bowl, type BowlDetails, type PhotoKind } from './api'
  import Field from './Field.svelte'
  import PhotoButton from './PhotoButton.svelte'
  import { follow } from './router.svelte'
  import { session } from './session.svelte'
  import StatusMark from './StatusMark.svelte'

  interface Props {
    bowl: Bowl
    number: number
    open: boolean
    readonly: boolean
    /** Uploads in progress for this bowl. */
    uploads: { label: number; extra: number }
    ontoggle: () => void
    onsave: (changes: Partial<BowlDetails>) => Promise<unknown>
    onupload: (kind: PhotoKind, files: File[]) => void
    onlookup: (serial: string) => Promise<unknown>
    onverify: () => void
    ondelete: () => void
    ondeletephoto: (id: number) => void
  }
  let {
    bowl,
    number,
    open,
    readonly,
    uploads,
    ontoggle,
    onsave,
    onupload,
    onlookup,
    onverify,
    ondelete,
    ondeletephoto,
  }: Props = $props()

  // In the order they appear in the bowl's name. Each with an example, shown as a hint while the field is empty.
  const fields: [keyof BowlDetails, string, string][] = [
    ['size', 'Size', '7"'],
    ['note', 'Note', 'F#+10'],
    ['alchemy', 'Alchemy', 'Rubber'],
  ]

  // What is in the serial number field, which may not be saved yet.
  let typed = $state<string | null>(null)
  let serial = $derived((typed ?? bowl.serial).trim())
  let lookingUp = $state(false)

  async function lookup() {
    lookingUp = true
    await onlookup(serial)
    lookingUp = false
  }

  let label = $derived(bowl.photos.find((p) => p.kind === 'label'))
  let extras = $derived(bowl.photos.filter((p) => p.kind === 'extra'))
  let status = $derived(
    uploads.label ? ('uploading' as const) : lookingUp ? ('checking' as const) : bowl.status,
  )
</script>

<li class="card" id="bowl-{bowl.id}">
  <button class="summary" aria-expanded={open} onclick={ontoggle}>
    <span class="number">{number}</span>
    <strong>{bowlName(bowl)}</strong>
    <span class="state"><StatusMark {status} /></span>
    <svg class="chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 6l5 5 5-5" /></svg>
  </button>

  <!-- Hidden rather than removed, so text that failed to save is not lost. -->
  <div class="details" hidden={!open}>
    {#if status === 'failed' && bowl.status_detail}
      <p class="notice">{bowl.status_detail}</p>
    {:else if bowl.verified_by}
      <p class="muted">Verified by {bowl.verified_by}</p>
    {:else if status === 'verified' && bowl.status_detail}
      <p class="muted">{bowl.status_detail}</p>
    {/if}
    {#if bowl.in_inventory}
      <a class="product" href={productUrl(bowl.id)} target="_blank" rel="noopener">View in Odoo ↗</a>
    {/if}

    <section>
      <h3>Label photo</h3>
      {#if label}
        <a class="label-link" href={photoUrl(label.id)} target="_blank" rel="noopener">
          <img class="label-photo" src={photoUrl(label.id)} alt="Serial number label" loading="lazy" />
        </a>
      {/if}
      {#if !readonly}
        <PhotoButton
          label={label ? 'Replace label photo' : 'Add label photo'}
          primary={!label}
          onfiles={(files) => onupload('label', files)}
        />
      {/if}
    </section>

    <div class="fields">
      <Field
        label="Serial number"
        value={bowl.serial}
        disabled={readonly}
        ontype={(text) => (typed = text)}
        onsave={async (serial) => {
          await onsave({ serial })
          typed = null
        }}
      />
      {#if !readonly}
        <div class="lookup">
          {#if session.user?.inventory_enabled}
            <button onclick={lookup} disabled={!serial || lookingUp}>
              {lookingUp ? 'Looking up…' : 'Look up in inventory'}
            </button>
          {:else}
            <p class="muted">
              {#if session.user?.is_admin}
                <a href="/admin" onclick={follow}>Add the inventory key</a> to look bowls up.
              {:else}
                An admin needs to add the inventory key before bowls can be looked up.
              {/if}
            </p>
          {/if}
        </div>
      {/if}
      {#each fields as [key, name, example] (key)}
        <Field
          label={name}
          placeholder={readonly ? undefined : `e.g. ${example}`}
          value={bowl[key]}
          disabled={readonly}
          onsave={(value) => onsave({ [key]: value })}
        />
      {/each}
      <div class="wide">
        <Field
          label="Previous location"
          value={bowl.previous_location}
          placeholder={readonly ? undefined : 'e.g. Bay 5 Shelf 5'}
          disabled={readonly}
          onsave={(previous_location) => onsave({ previous_location })}
        />
      </div>
    </div>

    {#if !readonly || extras.length}
      <section>
        <h3>Additional photos</h3>
        {#if extras.length || uploads.extra}
          <ul class="photos">
            {#each extras as photo, i (photo.id)}
              <li>
                <a href={photoUrl(photo.id)} target="_blank" rel="noopener">
                  <img src={photoUrl(photo.id)} alt="Bowl {number}, photo {i + 1}" loading="lazy" />
                </a>
                {#if !readonly}
                  <button
                    class="remove"
                    aria-label="Delete photo {i + 1}"
                    onclick={() => ondeletephoto(photo.id)}>×</button
                  >
                {/if}
              </li>
            {/each}
            {#if uploads.extra}<li class="muted">Uploading {uploads.extra}…</li>{/if}
          </ul>
        {/if}
        {#if !readonly}
          <PhotoButton label="Add photos" multiple onfiles={(files) => onupload('extra', files)} />
        {/if}
      </section>
    {/if}

    {#if !readonly}
      <div class="actions">
        {#if status === 'unchecked' || status === 'failed'}
          <button class="primary" onclick={onverify}>Verify by hand</button>
        {/if}
        <button class="danger" onclick={ondelete}>Remove bowl</button>
      </div>
    {/if}
  </div>
</li>

<style>
  li.card {
    padding: 0;
    scroll-margin-top: 1rem;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    padding: 0.75rem 1rem;
    border: 0;
    background: none;
    text-align: left;
  }
  .summary strong {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .summary:hover .chevron {
    color: var(--text);
  }
  /* Points down when there is more to open, up when it can be collapsed. */
  .chevron {
    flex: none;
    width: 1.25rem;
    height: 1.25rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    color: var(--muted);
    transition: transform 0.15s;
  }
  [aria-expanded='true'] .chevron {
    transform: rotate(180deg);
  }
  .number {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .details {
    display: grid;
    gap: 1.25rem;
    padding: 0.5rem 1rem 1rem;
  }
  .details[hidden] {
    display: none;
  }
  .product {
    justify-self: start;
  }
  .lookup {
    display: grid;
    align-items: end;
  }
  .lookup button {
    border-color: #d9a900;
    background: var(--yellow);
    color: var(--on-yellow);
    font-weight: 600;
  }
  .wide {
    grid-column: 1 / -1;
  }
  /* Only as wide as the photo, so clicking beside it does nothing. */
  .label-link {
    display: block;
    width: fit-content;
  }
  .label-photo {
    display: block;
    max-width: 100%;
    max-height: 14rem;
    margin-bottom: 0.75rem;
    border-radius: var(--radius);
  }
  .photos {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
  }
  .photos li {
    position: relative;
  }
  .photos img {
    display: block;
    width: 6rem;
    height: 6rem;
    object-fit: cover;
    border-radius: var(--radius);
  }
  .remove {
    position: absolute;
    top: 0;
    right: 0;
    width: 2.25rem;
    min-height: 2.25rem;
    padding: 0;
    font-size: 1.25rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .actions .danger {
    margin-left: auto;
  }
  /* On phones the status goes under the name, leaving the name more room. */
  @media (max-width: 36rem) {
    .summary {
      display: grid;
      grid-template-columns: auto minmax(0, 1fr) auto;
      gap: 0.25rem 0.75rem;
    }
    .state {
      grid-area: 2 / 2;
    }
    .chevron {
      grid-area: 1 / 3 / span 2;
    }
  }
</style>
