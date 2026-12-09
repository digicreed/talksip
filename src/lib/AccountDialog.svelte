<script lang="ts">
  import { untrack } from "svelte";
  import { aorOf, type AccountConfig } from "$lib/sip";

  let {
    initial,
    onsave,
    onremove,
    onclose,
  }: {
    /** The saved account, to edit; null for a new one. Never holds the password. */
    initial: AccountConfig | null;
    onsave: (account: AccountConfig) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  // A copy, so Cancel leaves the account in use untouched.
  let account = $state<AccountConfig>({
    displayName: "",
    username: "",
    domain: "",
    password: "",
    transport: "udp",
    mediaEncryption: "disabled",
    ...untrack(() => initial),
  });

  // The stored password belongs to the address it was saved under.
  const moved = $derived(!!initial && aorOf(initial) !== aorOf(account));

  function submit(e: SubmitEvent) {
    e.preventDefault();
    onsave({ ...account });
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <form class="sheet" onsubmit={submit}>
    <header>
      <h2>SIP account</h2>
      {#if initial}
        <button type="button" class="remove" onclick={onremove}>Remove</button>
      {/if}
    </header>

    {#if moved}
      <p class="note">Changing the username or domain makes this a new account. Enter its password.</p>
    {/if}
    <label>Username <input bind:value={account.username} required placeholder="1001" autocomplete="off" /></label>
    <label>Domain <input bind:value={account.domain} required placeholder="pbx.example.com" autocomplete="off" /></label>
    <label>
      Password
      <input
        type="password"
        bind:value={account.password}
        placeholder={initial && !moved ? "Saved. Leave blank to keep it" : ""}
        required={!initial || moved}
        autocomplete="off"
      />
    </label>
    <label>Display name <input bind:value={account.displayName} autocomplete="off" /></label>
    <div class="pair">
      <label>
        Transport
        <select bind:value={account.transport}>
          <option value="udp">UDP</option>
          <option value="tcp">TCP</option>
          <option value="tls">TLS</option>
        </select>
      </label>
      <label>
        Media encryption
        <select bind:value={account.mediaEncryption}>
          <option value="disabled">Disabled</option>
          <option value="optional">Optional (SRTP)</option>
          <option value="mandatory">Mandatory (SRTP)</option>
        </select>
      </label>
    </div>

    <div class="actions">
      <button type="button" class="ghost" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">{initial ? "Save" : "Register"}</button>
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
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .pair {
    display: grid;
    grid-template-columns: 92px 1fr;
    gap: 8px;
  }
</style>
