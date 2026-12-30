<script lang="ts">
  interface Props {
    label: string
    multiple?: boolean
    primary?: boolean
    onfiles: (files: File[]) => void
  }
  let { label, multiple = false, primary = false, onfiles }: Props = $props()

  function picked(event: Event & { currentTarget: HTMLInputElement }) {
    const files = [...(event.currentTarget.files ?? [])]
    event.currentTarget.value = '' // so the same file can be picked again
    if (files.length) onfiles(files)
  }
</script>

<!-- No `capture` attribute: it would force the camera and rule out existing
     photos. Naming exact types makes iPhones convert HEIC photos to JPEG. -->
<label class={['button', { primary }]}>
  {label}
  <input
    class="visually-hidden"
    type="file"
    accept="image/jpeg,image/png,image/webp"
    {multiple}
    onchange={picked}
  />
</label>
