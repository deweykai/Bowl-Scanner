<script lang="ts">
  import { errorMessage } from './api'

  /** A text field that saves itself when the user leaves it. */
  interface Props {
    label: string
    value: string
    onsave: (value: string) => Promise<unknown>
    type?: 'text' | 'date'
    placeholder?: string
    disabled?: boolean
    /** Called as the user types, before anything is saved. */
    ontype?: (text: string) => void
  }
  let { label, value, onsave, type = 'text', placeholder, disabled = false, ontype }: Props = $props()

  let text = $state('')
  // While true, `text` is the user's and must not be overwritten from `value`.
  let editing = $state(false)
  let error = $state('')

  $effect(() => {
    if (!editing) text = value
  })

  async function save() {
    if (!editing) return
    const submitted = text
    error = ''
    try {
      if (submitted.trim() !== value) await onsave(submitted.trim())
      if (text === submitted) editing = false
    } catch (e) {
      error = errorMessage(e)
    }
  }
</script>

<label class="field">
  <span>{label}</span>
  <input
    {type}
    {placeholder}
    {disabled}
    autocomplete="off"
    bind:value={text}
    oninput={(e) => {
      editing = true
      ontype?.(e.currentTarget.value)
    }}
    onblur={save}
    onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
    aria-invalid={error ? 'true' : undefined}
  />
  {#if error}<small class="error" role="alert">Not saved. {error}</small>{/if}
</label>
