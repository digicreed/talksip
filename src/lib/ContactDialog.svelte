<script lang="ts">
  import { untrack } from "svelte";
  import type { Contact } from "$lib/sip";

  let {
    initial,
    onsave,
    onremove,
    onclose,
  }: {
    /** The contact to edit; null for a new one. */
    initial: Contact | null;
    onsave: (contact: Contact) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  let contact = $state<Contact>({ name: "", number: "", ...untrack(() => initial) });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    onsave({ name: contact.name.trim(), number: contact.number.trim() });
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <form class="sheet" onsubmit={submit}>
    <header>
      <h2>{initial ? "Edit contact" : "New contact"}</h2>
      {#if initial}
        <button type="button" class="remove" onclick={onremove}>Delete</button>
      {/if}
    </header>

    <label>Name <input bind:value={contact.name} required autocomplete="off" /></label>
    <label>
      Number or SIP address
      <input bind:value={contact.number} required placeholder="1001 or alice@example.com" autocomplete="off" />
    </label>

    <div class="actions">
      <button type="button" class="ghost" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">Save</button>
    </div>
  </form>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 2px;
  }
  .remove {
    padding: 2px 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--danger);
    background: none;
    border: none;
  }
</style>
