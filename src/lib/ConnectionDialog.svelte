<script lang="ts">
  import { Globe, Server } from "@lucide/svelte";
  import { INTERVAL, KEEP, type Sample, type Summary } from "$lib/net";

  let {
    verdict,
    internet,
    services,
    checking,
    oncheck,
    onclose,
  }: {
    verdict: string;
    internet: { summary: Summary; history: Sample[] };
    services: { name: string; server: string; reason: string | null; summary: Summary; history: Sample[] }[];
    checking: boolean;
    oncheck: () => void;
    onclose: () => void;
  } = $props();

  const span = `last ${Math.round((INTERVAL * KEEP) / 60)} minutes`;
  const facts = (s: Summary) =>
    [s.ms !== null ? `${s.ms} ms` : "", s.loss ? `${Math.round(s.loss * 100)}% lost` : ""].filter(Boolean).join(" · ");
  /** Bar height for one check: taller is slower. */
  const height = (s: Sample) => (s.ok ? Math.min(100, 25 + (s.ms ?? 0) / 4) : 100);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

{#snippet bars(history: Sample[])}
  <div class="bars" title="Each bar is one check over the {span}; taller is slower, red got no answer">
    {#each { length: KEEP - history.length } as _}<i class="none"></i>{/each}
    {#each history as sample}<i class:lost={!sample.ok} style:height="{height(sample)}%"></i>{/each}
  </div>
{/snippet}

<div class="backdrop">
  <div class="sheet" role="dialog" aria-label="Connection">
    <h2>Connection</h2>
    <p class="verdict {internet.summary.level === 'good' && services.every((s) => s.summary.level === 'good') ? 'good' : ''}">{verdict}</p>

    <div class="card">
      <span class="icon"><Globe size={16} /></span>
      <span class="who">
        <span class="title">Internet</span>
        <span class="sub">Your own connection</span>
      </span>
      <span class="state">
        <span class="level {internet.summary.level}"><i class="led {internet.summary.level}"></i>{internet.summary.label}</span>
        <span class="sub">{facts(internet.summary) || " "}</span>
      </span>
      {@render bars(internet.history)}
    </div>

    {#each services as service}
      <div class="card">
        <span class="icon"><Server size={16} /></span>
        <span class="who">
          <span class="title">{service.name}</span>
          <span class="sub" title={service.server}>{service.server}</span>
        </span>
        <span class="state">
          <span class="level {service.summary.level}"><i class="led {service.summary.level}"></i>{service.summary.label}</span>
          <span class="sub">{facts(service.summary) || " "}</span>
        </span>
        {@render bars(service.history)}
        {#if service.reason && service.summary.level === "bad"}<span class="reason">{service.reason}</span>{/if}
      </div>
    {:else}
      <p>No account yet, so there is no calling service to check.</p>
    {/each}

    <div class="actions">
      <button type="button" class="ghost" disabled={checking} onclick={oncheck}>{checking ? "Checking…" : "Check now"}</button>
      <button type="button" class="primary" onclick={onclose}>Done</button>
    </div>
  </div>
</div>

<style>
  .verdict {
    padding: 9px 11px;
    margin: 0 0 2px;
    font-size: 12.5px;
    font-weight: 500;
    line-height: 1.45;
    color: var(--text);
    background: var(--key-press);
    border-radius: 10px;
  }
  .verdict.good {
    color: var(--accent-deep);
    background: var(--accent-soft);
  }
  .card {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 8px 10px;
    align-items: center;
    padding: 10px 11px;
    border: 1px solid var(--border);
    border-radius: 12px;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    color: var(--muted);
    background: var(--key-press);
    border-radius: 50%;
  }
  .state {
    display: grid;
    justify-items: end;
  }
  .level {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    font-size: 12.5px;
    font-weight: 700;
    white-space: nowrap;
  }
  .level.good {
    color: var(--accent);
  }
  .level.fair {
    color: var(--warn);
  }
  .level.bad {
    color: var(--danger);
  }
  .bars {
    display: flex;
    grid-column: 1 / -1;
    gap: 3px;
    align-items: flex-end;
    height: 18px;
  }
  .bars i {
    flex: 1;
    min-height: 3px;
    background: var(--accent);
    border-radius: 2px;
    opacity: 0.75;
  }
  .bars .lost {
    background: var(--danger);
  }
  .bars .none {
    height: 3px;
    background: var(--border);
  }
  .reason {
    grid-column: 1 / -1;
    font-size: 11px;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
  @media (prefers-color-scheme: dark) {
    .verdict.good {
      color: var(--accent);
    }
  }
</style>
