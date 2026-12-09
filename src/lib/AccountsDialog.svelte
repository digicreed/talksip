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
  const LED: Record<RegState, string> = { unregistered: "unknown", registering: "fair", registered: "good", failed: "bad" };
  const several = $derived(accounts.length > 1);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <div class="sheet" role="dialog" aria-label="Accounts">
    <h2>Accounts</h2>
    <p>
      {several
        ? "Every account receives calls. The selected one places calls and sends messages."
        : "This account places and receives your calls."}
    </p>
    <ul>
      {#each accounts as account, index (aorOf(account))}
        {@const aor = aorOf(account)}
        {@const state = regs[aor]?.state ?? "unregistered"}
        {@const reason = state === "failed" ? regs[aor]?.reason : null}
        <li class:selected={several && index === 0}>
          <label title={several ? "Use for outgoing calls" : ""}>
            {#if several}
              <input type="radio" name="outgoing" checked={index === 0} onchange={() => onselect(account)} />
            {/if}
            <span class="who">
              <span class="title">{account.displayName.trim() || account.username}</span>
              <span class="sub" title={aor}>{aor}</span>
              <span class="status {state}" title={reason ?? ""}>
                <i class="led {LED[state]}"></i>
                <span>{STATE[state]}{#if reason}{" · "}{reason}{:else if several && index === 0}{" · Outgoing"}{/if}</span>
              </span>
            </span>
          </label>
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
    display: grid;
    gap: 6px;
    padding: 0;
    margin: 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 9px 6px 9px 11px;
    border: 1px solid var(--border);
    border-radius: 12px;
  }
  li.selected {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  }
  li label {
    display: flex;
    flex: 1;
    gap: 10px;
    align-items: center;
    min-width: 0;
  }
  li label:has(input) {
    cursor: pointer;
  }
  li input {
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
  }
  .title {
    font-size: 13.5px;
    color: var(--text);
  }
  .sub {
    font-weight: 400;
  }
  .status {
    display: flex;
    gap: 6px;
    align-items: center;
    min-width: 0;
    margin-top: 3px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .status span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .status.registered {
    color: var(--accent);
  }
  .status.registering {
    color: var(--warn);
  }
  .status.failed {
    color: var(--danger);
  }
  .actions .ghost {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
  }
</style>
