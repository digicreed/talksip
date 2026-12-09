<script lang="ts">
  import { Pencil, Plus } from "@lucide/svelte";
  import { aorOf, type AccountConfig, type RegState } from "$lib/sip";

  let {
    accounts,
    regs,
    max,
    onselect,
    onedit,
    onadd,
    onclose,
  }: {
    /** Saved accounts; the first one places outgoing calls. */
    accounts: AccountConfig[];
    regs: Record<string, { state: RegState; reason: string | null }>;
    max: number;
    onselect: (account: AccountConfig) => void;
    onedit: (account: AccountConfig) => void;
    onadd: () => void;
    onclose: () => void;
  } = $props();

  const STATE: Record<RegState, string> = {
    unregistered: "Offline",
    registering: "Connecting",
    registered: "Online",
    failed: "Failed",
  };
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <div class="sheet" role="dialog" aria-label="Accounts">
    <h2>Accounts</h2>
    <p>All accounts receive calls. The selected one places calls and sends messages.</p>
    <ul>
      {#each accounts as account, index (aorOf(account))}
        {@const aor = aorOf(account)}
        {@const state = regs[aor]?.state ?? "unregistered"}
        <li>
          <label title="Use for outgoing calls">
            <input type="radio" name="outgoing" checked={index === 0} onchange={() => onselect(account)} />
            <span class="who">
              <span class="title">{account.displayName.trim() || account.username}</span>
              <span class="sub">{aor}</span>
            </span>
          </label>
          <span class="status {state}" title={regs[aor]?.reason ?? ""}>{STATE[state]}</span>
          <button type="button" class="edit" title="Edit account" onclick={() => onedit(account)}>
            <Pencil size={14} />
          </button>
        </li>
      {/each}
    </ul>
    <div class="actions">
      <button type="button" class="ghost" disabled={accounts.length >= max} title={accounts.length >= max ? `Up to ${max} accounts` : ""} onclick={onadd}>
        <Plus size={14} /> Add account
      </button>
      <button type="button" class="primary" onclick={onclose}>Done</button>
    </div>
  </div>
</div>

<style>
  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0;
    margin: 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 6px 0;
  }
  li label {
    display: flex;
    flex: 1;
    flex-direction: row;
    gap: 10px;
    align-items: center;
    min-width: 0;
    cursor: pointer;
  }
  li input {
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .sub {
    font-size: 12px;
    font-weight: 400;
    color: var(--muted);
  }
  .status {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .status.registered {
    color: var(--accent);
  }
  .status.failed {
    color: var(--danger);
  }
  .edit {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 50%;
  }
  .edit:hover {
    color: var(--text);
    background: var(--key-press);
  }
  .actions .ghost {
    display: inline-flex;
    gap: 4px;
    align-items: center;
  }
</style>
