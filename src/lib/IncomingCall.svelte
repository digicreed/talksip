<script lang="ts">
  import { MessageSquare, Phone, PhoneOff, User } from "@lucide/svelte";

  let {
    name,
    number,
    line,
    onanswer,
    ondecline,
    onmessage,
  }: {
    /** Contact name, or the number when the caller is not a contact. */
    name: string;
    number: string;
    /** Which account is ringing; empty with a single account. */
    line: string;
    onanswer: () => void;
    ondecline: () => void;
    /** Decline and open a chat with the caller. */
    onmessage: () => void;
  } = $props();

  const known = $derived(name !== number);
</script>

<section class="incoming" aria-live="assertive">
  <div class="label">Incoming call{line ? ` · ${line}` : ""}</div>

  <div class="caller">
    <div class="avatar">
      <span class="ring"></span>
      <span class="ring late"></span>
      <span class="face">
        {#if known}{name.charAt(0).toUpperCase()}{:else}<User size={34} />{/if}
      </span>
    </div>
    <div class="name">{name}</div>
    {#if known}<div class="number">{number}</div>{/if}
  </div>

  <button class="reply" onclick={onmessage}>
    <MessageSquare size={14} /> Decline with a message
  </button>

  <div class="buttons">
    <button class="act decline" onclick={ondecline}>
      <span class="circle"><PhoneOff size={24} /></span>
      Decline
    </button>
    <button class="act answer" onclick={onanswer}>
      <span class="circle"><Phone size={24} /></span>
      Answer
    </button>
  </div>
</section>

<style>
  .incoming {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    min-height: 0;
    padding: 18px 20px 22px;
    background: radial-gradient(120% 60% at 50% 0%, var(--accent-soft), transparent 70%);
  }
  .label {
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-deep);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .caller {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 6px;
    align-items: center;
    justify-content: center;
    width: 100%;
    min-height: 0;
  }
  .avatar {
    position: relative;
    display: grid;
    place-items: center;
    width: 104px;
    height: 104px;
    margin-bottom: 18px;
  }
  .face {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    font-size: 40px;
    font-weight: 600;
    color: #fff;
    background: var(--brand-gradient);
    border-radius: 50%;
    box-shadow: 0 10px 26px rgb(0 122 78 / 0.28);
  }
  .ring {
    position: absolute;
    inset: 0;
    border: 2px solid var(--accent);
    border-radius: 50%;
    opacity: 0;
    animation: pulse 2s ease-out infinite;
  }
  .ring.late {
    animation-delay: 1s;
  }
  @keyframes pulse {
    0% {
      opacity: 0.55;
      transform: scale(1);
    }
    100% {
      opacity: 0;
      transform: scale(1.65);
    }
  }
  .name {
    max-width: 100%;
    overflow: hidden;
    font-size: 26px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .number {
    font-size: 14px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .reply {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    padding: 7px 14px;
    margin-bottom: 22px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 999px;
  }
  .reply:hover {
    color: var(--text);
  }
  .buttons {
    display: flex;
    justify-content: space-around;
    width: 100%;
    max-width: 280px;
  }
  .act {
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: center;
    padding: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    background: none;
    border: none;
  }
  .circle {
    display: grid;
    place-items: center;
    width: 64px;
    height: 64px;
    color: #fff;
    border-radius: 50%;
    transition: transform 0.12s ease;
  }
  .act:hover .circle {
    transform: scale(1.06);
  }
  .act:active .circle {
    transform: scale(0.96);
  }
  .act:focus-visible {
    outline: none;
  }
  .act:focus-visible .circle {
    outline: 3px solid var(--accent-soft);
    outline-offset: 3px;
  }
  .decline .circle {
    background: var(--danger);
    box-shadow: 0 8px 20px rgb(229 72 77 / 0.3);
  }
  .answer .circle {
    background: var(--brand-gradient);
    box-shadow: 0 8px 20px rgb(0 181 116 / 0.35);
    animation: nudge 2s ease-in-out infinite;
  }
  @keyframes nudge {
    0%,
    100% {
      transform: translateY(0);
    }
    50% {
      transform: translateY(-4px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .ring,
    .answer .circle {
      animation: none;
    }
  }
</style>
