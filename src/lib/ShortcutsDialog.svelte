<script lang="ts">
  import { untrack } from "svelte";
  import { Plus, Trash2 } from "@lucide/svelte";
  import type { Shortcut } from "$lib/sip";

  const MAX = 12;

  let {
    initial,
    onsave,
    onclose,
  }: {
    initial: Shortcut[];
    onsave: (shortcuts: Shortcut[]) => void;
    onclose: () => void;
  } = $props();

  // A copy, so Cancel leaves the saved shortcuts untouched.
  let shortcuts = $state<Shortcut[]>(untrack(() => initial).map((s) => ({ ...s })));

  function submit(e: SubmitEvent) {
    e.preventDefault();
    onsave(
      shortcuts
        .map((s) => ({ ...s, label: s.label.trim(), number: s.number.trim() }))
        .filter((s) => s.number)
        .map((s) => ({ ...s, label: s.label || s.number })),
    );
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <form class="sheet" onsubmit={submit}>
    <h2>Shortcuts</h2>
    <p>One-click buttons on the keypad: call a number, transfer the current call to it, or send tones during a call.</p>
    <div class="rows">
      {#each shortcuts as shortcut, index}
        <div class="row">
          <input bind:value={shortcut.label} placeholder="Label" aria-label="Label" autocomplete="off" />
          <input bind:value={shortcut.number} placeholder="Number" aria-label="Number or tones" autocomplete="off" required />
          <select bind:value={shortcut.action} aria-label="Action">
            <option value="call">Call</option>
            <option value="transfer">Transfer</option>
            <option value="dtmf">Tones</option>
          </select>
          <button type="button" class="remove" title="Remove" onclick={() => shortcuts.splice(index, 1)}>
            <Trash2 size={14} />
          </button>
        </div>
      {:else}
        <div class="none">No shortcuts yet</div>
      {/each}
    </div>
    <button
      type="button"
      class="add"
      disabled={shortcuts.length >= MAX}
      onclick={() => shortcuts.push({ label: "", number: "", action: "call" })}
    >
      <Plus size={14} /> Add shortcut
    </button>
    <div class="actions">
      <button type="button" class="ghost" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">Save</button>
    </div>
  </form>
</div>

<style>
  .rows {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 46vh;
    overflow-y: auto;
  }
  .row {
    display: grid;
    grid-template-columns: 1.2fr 1fr 80px 26px;
    gap: 4px;
    align-items: center;
  }
  .none {
    padding: 10px 0;
    font-size: 12px;
    color: var(--muted);
    text-align: center;
  }
  .remove {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 50%;
  }
  .remove:hover {
    color: var(--danger);
    background: var(--key-press);
  }
  .add {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    align-self: flex-start;
    padding: 4px 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-deep);
    background: none;
    border: none;
  }
  .add:disabled {
    color: var(--muted);
  }
</style>
