<script lang="ts">
  /** Thumbnails that open the full photo, with a delete button on each. */
  interface Props {
    photos: { id: number; url: string }[]
    /** What the photos show, to describe them to screen readers. */
    subject: string
    uploading: number
    readonly: boolean
    ondelete: (id: number) => void
  }
  let { photos, subject, uploading, readonly, ondelete }: Props = $props()
</script>

{#if photos.length || uploading}
  <ul>
    {#each photos as photo, i (photo.id)}
      <li>
        <a href={photo.url} target="_blank" rel="noopener">
          <img src={photo.url} alt="{subject}, photo {i + 1}" loading="lazy" />
        </a>
        {#if !readonly}
          <button aria-label="Delete photo {i + 1}" onclick={() => ondelete(photo.id)}>×</button>
        {/if}
      </li>
    {/each}
    {#if uploading}<li class="muted">Uploading {uploading}…</li>{/if}
  </ul>
{/if}

<style>
  ul {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
  }
  li {
    position: relative;
  }
  img {
    display: block;
    width: 6rem;
    height: 6rem;
    object-fit: cover;
    border-radius: var(--radius);
  }
  button {
    position: absolute;
    top: 0;
    right: 0;
    width: 2.25rem;
    min-height: 2.25rem;
    padding: 0;
    font-size: 1.25rem;
  }
</style>
