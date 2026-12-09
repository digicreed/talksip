<script lang="ts">
  import { tick } from "svelte";
  import { ArrowLeft, MessageSquare, Phone, Send, Trash2 } from "@lucide/svelte";
  import type { ChatMessage } from "$lib/sip";

  let {
    messages,
    unread,
    peer = $bindable(null),
    nameFor,
    onsend,
    ondelete,
    oncall,
  }: {
    /** Every message, oldest first. */
    messages: ChatMessage[];
    /** Unread count per peer. */
    unread: Record<string, number>;
    /** The open conversation, or null for the list. */
    peer?: string | null;
    nameFor: (number: string) => string;
    onsend: (peer: string, text: string) => void;
    ondelete: (peer: string) => void;
    oncall: (peer: string) => void;
  } = $props();

  let draft = $state("");
  let newPeer = $state("");
  let thread = $state<HTMLElement | null>(null);

  /** One row per peer, most recent conversation first. */
  const conversations = $derived.by(() => {
    const last = new Map<string, ChatMessage>();
    for (const message of messages) last.set(message.peer, message);
    return [...last.values()].sort((a, b) => b.at - a.at);
  });
  const shown = $derived(messages.filter((m) => m.peer === peer));

  // Keep the newest message in view.
  $effect(() => {
    if (shown.length && thread) tick().then(() => thread?.scrollTo(0, thread.scrollHeight));
  });

  function time(at: number) {
    const date = new Date(at);
    const clock = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    return date.toDateString() === new Date().toDateString()
      ? clock
      : `${date.toLocaleDateString([], { month: "short", day: "numeric" })}, ${clock}`;
  }

  function start(e: SubmitEvent) {
    e.preventDefault();
    const target = newPeer.trim();
    if (!target) return;
    peer = target;
    newPeer = "";
  }

  function send(e: SubmitEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || !peer) return;
    onsend(peer, text);
    draft = "";
  }
</script>

{#if peer}
  <section class="chat">
    <header>
      <button title="Back" onclick={() => (peer = null)}><ArrowLeft size={16} /></button>
      <span class="who">{nameFor(peer)}</span>
      <button title="Call" onclick={() => oncall(peer!)}><Phone size={15} /></button>
      <button
        title="Delete conversation"
        onclick={() => {
          ondelete(peer!);
          peer = null;
        }}
      >
        <Trash2 size={15} />
      </button>
    </header>
    <div class="thread" bind:this={thread}>
      {#each shown as message}
        <div class="bubble" class:out={message.outgoing}>
          {message.text}
          <time>{time(message.at)}</time>
        </div>
      {:else}
        <p class="hint">No messages yet</p>
      {/each}
    </div>
    <form class="compose" onsubmit={send}>
      <input bind:value={draft} placeholder="Message" aria-label="Message" autocomplete="off" />
      <button type="submit" title="Send" disabled={!draft.trim()}><Send size={15} /></button>
    </form>
  </section>
{:else}
  <section class="list">
    <form class="toolbar" onsubmit={start}>
      <input bind:value={newPeer} placeholder="Number or address" aria-label="Start a chat with" spellcheck="false" />
      <button type="submit" class="add" title="Start chat" disabled={!newPeer.trim()}><MessageSquare size={15} /></button>
    </form>
    {#each conversations as last}
      <button class="item" onclick={() => (peer = last.peer)}>
        <span class="badge in">{nameFor(last.peer).charAt(0).toUpperCase()}</span>
        <span class="who">
          <span class="title">{nameFor(last.peer)}</span>
          <span class="sub">{last.outgoing ? "You: " : ""}{last.text}</span>
        </span>
        {#if unread[last.peer]}
          <span class="count">{unread[last.peer]}</span>
        {:else}
          <time>{time(last.at)}</time>
        {/if}
      </button>
    {:else}
      <div class="empty"><MessageSquare size={26} /><p>No chats yet</p></div>
    {/each}
  </section>
{/if}

<style>
  /* Fill the space between the header and the tab bar. */
  section {
    flex: 1;
    min-height: 0;
  }
  .chat {
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px 8px 6px;
    border-bottom: 1px solid var(--border);
  }
  header .who {
    flex: 1;
    min-width: 0;
    padding-left: 4px;
    overflow: hidden;
    font-size: 13px;
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  header button {
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    padding: 0;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 8px;
  }
  header button:hover {
    color: var(--text);
    background: var(--key-press);
  }
  .thread {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    overflow-y: auto;
  }
  .bubble {
    align-self: flex-start;
    max-width: 82%;
    padding: 6px 10px;
    font-size: 12.5px;
    line-height: 1.35;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 12px 12px 12px 4px;
    user-select: text;
  }
  .bubble.out {
    align-self: flex-end;
    color: #fff;
    background: var(--accent-deep);
    border-color: transparent;
    border-radius: 12px 12px 4px 12px;
  }
  .bubble time {
    display: block;
    margin-top: 2px;
    font-size: 9.5px;
    opacity: 0.7;
  }
  .hint {
    margin: auto;
    font-size: 12px;
    color: var(--muted);
  }
  .compose {
    display: flex;
    gap: 6px;
    padding: 8px 10px;
    border-top: 1px solid var(--border);
  }
  .compose input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 12px;
    font-size: 12.5px;
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 999px;
    outline-color: var(--accent);
    user-select: text;
  }
  .compose button {
    flex: none;
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    padding: 0;
    color: #fff;
    background: var(--brand-gradient);
    border: none;
    border-radius: 50%;
  }
  .compose button:disabled,
  .toolbar .add:disabled {
    opacity: 0.45;
  }
</style>
