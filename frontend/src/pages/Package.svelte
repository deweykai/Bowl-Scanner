<script lang="ts">
  import { onDestroy, tick } from 'svelte'
  import {
    api,
    bowlName,
    errorMessage,
    packagePhotoUrl,
    type Bowl,
    type BowlDetails,
    type Package,
    type PackageDetail,
    type PhotoKind,
    type User,
  } from '../lib/api'
  import BowlRow from '../lib/BowlRow.svelte'
  import Field from '../lib/Field.svelte'
  import PackageBadge from '../lib/PackageBadge.svelte'
  import PhotoButton from '../lib/PhotoButton.svelte'
  import PhotoGrid from '../lib/PhotoGrid.svelte'
  import { cameFrom, follow, navigate } from '../lib/router.svelte'

  const POLL_MS = 1500

  let { id, user }: { id: number; user: User } = $props()

  let pkg = $state<PackageDetail | null>(null)
  let error = $state('')
  let openBowl = $state<number | null>(null)
  let uploads = $state<Record<number, { label: number; extra: number }>>({})
  let packageUploads = $state(0)
  const noUploads = { label: 0, extra: 0 }

  const back = cameFrom() === '/bowls' ? { href: '/bowls', name: 'Bowls' } : { href: '/', name: 'Packages' }

  let closed = $derived(pkg?.status === 'closed')
  // The server enforces this too.
  let mayEdit = $derived(user.is_admin || pkg?.created_by_id === user.id)
  let locked = $derived(closed || !mayEdit)
  let uploading = $derived(
    packageUploads > 0 || Object.values(uploads).some((u) => u.label + u.extra > 0),
  )
  let checking = $derived(pkg?.bowls.some((b) => b.status === 'checking') ?? false)
  let blocker = $derived.by(() => {
    if (!pkg) return ''
    if (!pkg.destination) return 'Set a destination to confirm this package.'
    if (!pkg.bowls.length) return 'Add a bowl to confirm this package.'
    if (uploading) return 'Waiting for photos to upload.'
    const left = pkg.bowls.filter((b) => b.status !== 'verified').length
    return left ? `${left} of ${pkg.bowls.length} bowls still to verify.` : ''
  })

  // Counts changes made here, so a refresh that overlapped one is discarded
  // instead of briefly undoing it on screen.
  let changes = 0

  // Changes run one at a time, in the order made: leaving a field to press
  // "Verify" saves the field first.
  let queue: Promise<unknown> = Promise.resolve()
  function enqueue<T>(change: () => Promise<T>): Promise<T> {
    const result = queue.then(change).finally(() => changes++)
    queue = result.catch(() => {})
    return result
  }

  /** For buttons: shows a failure at the top of the page. */
  async function attempt(action: () => Promise<unknown>) {
    error = ''
    try {
      await action()
    } catch (e) {
      error = errorMessage(e)
    }
  }

  async function refresh() {
    const before = changes
    const latest = await api.package(id)
    if (before === changes) pkg = latest
  }

  /** Opens a bowl and brings it into view. */
  async function show(bowlId: number) {
    openBowl = bowlId
    await tick()
    document.getElementById(`bowl-${bowlId}`)?.scrollIntoView({ behavior: 'smooth' })
  }

  function putBowl(bowl: Bowl) {
    if (pkg) pkg.bowls = pkg.bowls.map((b) => (b.id === bowl.id ? bowl : b))
  }

  void attempt(async () => {
    await refresh()
    // The list of all bowls links to a particular one.
    const linked = Number(/^#bowl-(\d+)$/.exec(location.hash)?.[1])
    if (pkg?.bowls.some((b) => b.id === linked)) await show(linked)
  })

  // While anything is being checked, poll for the result.
  $effect(() => {
    if (!checking) return
    const timer = setInterval(() => refresh().catch(() => {}), POLL_MS)
    return () => clearInterval(timer)
  })

  // Leaving mid-upload would lose the photo.
  const warn = (event: BeforeUnloadEvent) => uploading && event.preventDefault()
  window.addEventListener('beforeunload', warn)
  onDestroy(() => window.removeEventListener('beforeunload', warn))

  const savePackage = (update: Partial<Package>) =>
    enqueue(async () => {
      Object.assign(pkg!, await api.updatePackage(id, update))
    })

  const saveBowl = (bowlId: number, update: Partial<BowlDetails>) =>
    enqueue(async () => putBowl(await api.updateBowl(bowlId, update)))

  const addBowl = () =>
    attempt(() =>
      enqueue(async () => {
        const bowl = await api.createBowl(id)
        pkg!.bowls.push(bowl)
        await show(bowl.id)
      }),
    )

  const lookup = (bowlId: number, serial: string) =>
    attempt(() => enqueue(async () => putBowl(await api.lookupBowl(bowlId, serial))))

  const verify = (bowlId: number) =>
    attempt(() => enqueue(async () => putBowl(await api.verifyBowl(bowlId))))

  function removeBowl(bowl: Bowl) {
    if (!confirm(`Remove ${bowlName(bowl)} and its photos from the package?`)) return
    void attempt(() =>
      enqueue(async () => {
        await api.deleteBowl(bowl.id)
        pkg!.bowls = pkg!.bowls.filter((b) => b.id !== bowl.id)
      }),
    )
  }

  function deletePhoto(photoId: number) {
    if (!confirm('Delete this photo?')) return
    void attempt(() => enqueue(async () => putBowl(await api.deletePhoto(photoId))))
  }

  // Uploads can be slow, so they stay out of the queue and never hold up
  // work on the next bowl.
  function upload(bowlId: number, kind: PhotoKind, files: File[]) {
    uploads[bowlId] ??= { label: 0, extra: 0 }
    const counts = uploads[bowlId]
    counts[kind] += files.length
    void attempt(async () => {
      try {
        for (const file of files) {
          try {
            putBowl(await api.uploadPhoto(bowlId, kind, file))
          } finally {
            changes++
          }
        }
      } catch (e) {
        const row = pkg?.bowls.findIndex((b) => b.id === bowlId) ?? -1
        throw new Error(`Photo for bowl ${row + 1} was not saved. ${errorMessage(e)}`)
      } finally {
        counts[kind] -= files.length
      }
    })
  }

  function uploadPackagePhotos(files: File[]) {
    packageUploads += files.length
    void attempt(async () => {
      try {
        for (const file of files) {
          try {
            pkg!.photos = await api.uploadPackagePhoto(id, file)
          } finally {
            changes++
          }
        }
      } catch (e) {
        throw new Error(`Package photo was not saved. ${errorMessage(e)}`)
      } finally {
        packageUploads -= files.length
      }
    })
  }

  function deletePackagePhoto(photoId: number) {
    if (!confirm('Delete this photo?')) return
    void attempt(() =>
      enqueue(async () => {
        pkg!.photos = await api.deletePackagePhoto(photoId)
      }),
    )
  }

  function deletePackage() {
    const count = pkg!.bowls.length
    const contents = count
      ? ` with its ${count === 1 ? 'bowl' : `${count} bowls`} and all photos`
      : pkg!.photos.length
        ? ' and its photos'
        : ''
    if (!confirm(`Delete ${pkg!.reference}${contents}? This can't be undone.`)) return
    void attempt(() =>
      enqueue(async () => {
        await api.deletePackage(id)
        navigate(back.href)
      }),
    )
  }

  const setStatus = (change: (id: number) => Promise<Package>) =>
    attempt(() =>
      enqueue(async () => {
        Object.assign(pkg!, await change(id))
      }),
    )
</script>

<main>
  <a href={back.href} onclick={follow}>← {back.name}</a>

  {#if error}<p class="error banner" role="alert">{error}</p>{/if}

  {#if pkg}
    <div class="heading">
      <h1>{pkg.reference}</h1>
      <PackageBadge status={pkg.status} />
      <span class="muted">Created by {pkg.created_by}</span>
    </div>

    {#if !mayEdit}
      <p class="muted">Only {pkg.created_by} or an admin can change this package.</p>
    {/if}

    <section class="card fields">
      <Field
        label="Source"
        value={pkg.source}
        disabled={locked}
        onsave={(source) => savePackage({ source })}
      />
      <Field
        label="Destination"
        placeholder={locked ? undefined : 'Where is this package going?'}
        value={pkg.destination}
        disabled={locked}
        onsave={(destination) => savePackage({ destination })}
      />
      <Field
        label="Date"
        type="date"
        value={pkg.package_date}
        disabled={locked}
        onsave={(package_date) => savePackage({ package_date })}
      />
      <Field
        label="Reference number"
        value={pkg.reference_number}
        disabled={locked}
        onsave={(reference_number) => savePackage({ reference_number })}
      />
    </section>

    <h2>Bowls ({pkg.bowls.length})</h2>
    <ul class="list">
      {#each pkg.bowls as bowl, i (bowl.id)}
        <BowlRow
          {bowl}
          number={i + 1}
          open={openBowl === bowl.id}
          readonly={locked}
          uploads={uploads[bowl.id] ?? noUploads}
          ontoggle={() => (openBowl = openBowl === bowl.id ? null : bowl.id)}
          onsave={(update) => saveBowl(bowl.id, update)}
          onupload={(kind, files) => upload(bowl.id, kind, files)}
          onlookup={(serial) => lookup(bowl.id, serial)}
          onverify={() => verify(bowl.id)}
          ondelete={() => removeBowl(bowl)}
          ondeletephoto={deletePhoto}
        />
      {:else}
        <li class="muted">No bowls yet.</li>
      {/each}
    </ul>

    {#if mayEdit}
      <button onclick={addBowl} disabled={closed}>Add bowl</button>
    {/if}

    {#if !locked || pkg.photos.length}
      <h2 id="package-photos">Package photos</h2>
      <section class="card" aria-labelledby="package-photos">
        <PhotoGrid
          photos={pkg.photos.map((p) => ({ id: p.id, url: packagePhotoUrl(p.id) }))}
          subject="Package {pkg.reference}"
          uploading={packageUploads}
          readonly={locked}
          ondelete={deletePackagePhoto}
        />
        {#if !locked}
          <PhotoButton label="Add package photos" multiple onfiles={uploadPackagePhotos} />
        {/if}
      </section>
    {/if}

    {#if mayEdit}
      <div class="confirm">
        {#if closed}
          <button class="primary" onclick={() => setStatus(api.reopenPackage)}>Reopen package</button>
          <span class="muted">Reopen to make changes.</span>
        {:else}
          <button
            class="primary"
            onclick={() => setStatus(api.closePackage)}
            disabled={blocker !== ''}>Confirm package</button
          >
          <span class="muted">{blocker}</span>
        {/if}
      </div>
      <button class="danger delete" onclick={deletePackage} disabled={closed}>Delete package</button>
    {/if}
  {:else if !error}
    <p class="muted">Loading…</p>
  {/if}
</main>

<style>
  .heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
  }
  /* Set apart, so it isn't pressed by mistake. */
  .delete {
    justify-self: center;
    margin-top: 1.5rem;
  }
  .confirm {
    display: grid;
    gap: 0.5rem;
    text-align: center;
    padding-top: 1rem;
    border-top: 1px solid var(--line);
  }
  /* Errors can come from a row far down the page. */
  .banner {
    position: sticky;
    top: 0.5rem;
    z-index: 1;
  }
</style>
