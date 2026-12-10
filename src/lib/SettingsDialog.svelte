<script lang="ts">
  import { onMount, untrack } from "svelte";
  import * as sip from "$lib/sip";
  import type { AudioDevice, Codec, Settings } from "$lib/sip";
  import { ChevronDown, ChevronUp } from "@lucide/svelte";

  let {
    initial,
    storeApp = false,
    onsave,
    onclose,
  }: {
    initial: Settings;
    /** The Microsoft Store build: Windows owns startup and link handling. */
    storeApp?: boolean;
    onsave: (settings: Settings) => void;
    onclose: () => void;
  } = $props();

  // A copy, so Cancel discards the changes.
  let settings = $state<Settings>({ ...untrack(() => initial) });
  let devices = $state<AudioDevice[]>([]);
  // Offered top to bottom; unticked ones are never used.
  let codecs = $state<Codec[]>([]);
  const verifyTlsAtStart = untrack(() => initial.verifyTls);
  // The same wording as before on Windows; neutral on macOS and Linux.
  const startupLabel = navigator.userAgent.includes("Windows")
    ? "Start with Windows, in the tray"
    : "Start when I sign in, in the tray";

  const CODEC_NAMES: Record<string, string> = {
    PCMU: "G.711 µ-law",
    PCMA: "G.711 A-law",
    G722: "G.722 (HD)",
    GSM: "GSM",
    iLBC: "iLBC",
    speex: "Speex",
    opus: "Opus",
    L16: "Linear PCM",
  };

  function codecName(id: string) {
    const [name, rate] = id.split("/");
    const label = CODEC_NAMES[name] ?? name;
    // Only these come in several variants, so only they need the rate shown.
    if (name !== "speex" && name !== "L16") return label;
    return `${label} ${Number(rate) / 1000} kHz${id.endsWith("/2") ? " stereo" : ""}`;
  }

  function moveCodec(index: number, by: number) {
    const to = index + by;
    if (to < 0 || to >= codecs.length) return;
    [codecs[index], codecs[to]] = [codecs[to], codecs[index]];
  }

  // "Wave mapper" is Windows' name for the default device, offered above.
  const real = $derived(devices.filter((d) => !d.name.startsWith("Wave mapper")));
  const inputs = $derived(real.filter((d) => d.input));
  const outputs = $derived(real.filter((d) => d.output));
  const ringtoneName = $derived(settings.ringtone?.split(/[\\/]/).pop() ?? "Built-in ring");

  async function chooseRingtone() {
    const path = await sip.ringtonePick();
    if (path) settings.ringtone = path;
  }
  const percent = (level: number) => `${Math.round(level * 100)}%`;

  onMount(async () => {
    if (!sip.inTauri) return;
    devices = await sip.audioDevices();
    codecs = await sip.codecs();
  });

  const anyCodec = $derived(!codecs.length || codecs.some((c) => c.enabled));

  function submit(e: SubmitEvent) {
    e.preventDefault();
    onsave({
      ...settings,
      stunServer: settings.stunServer.trim(),
      codecs: codecs.filter((c) => c.enabled).map((c) => c.id),
    });
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="backdrop">
  <form class="sheet" onsubmit={submit}>
    <h2>Settings</h2>

    <label>
      Microphone
      <select bind:value={settings.micDevice}>
        <option value={null}>System default</option>
        {#each inputs as device}
          <option value={device.name}>{device.name}</option>
        {/each}
      </select>
    </label>
    <label>
      <span class="row">Microphone level <output>{percent(settings.micVolume)}</output></span>
      <input type="range" min="0" max="2" step="0.05" bind:value={settings.micVolume} />
    </label>

    <label>
      Speaker
      <select bind:value={settings.speakerDevice}>
        <option value={null}>System default</option>
        {#each outputs as device}
          <option value={device.name}>{device.name}</option>
        {/each}
      </select>
    </label>
    <label>
      Ring on
      <select bind:value={settings.ringDevice}>
        <option value={null}>Same as speaker</option>
        {#each outputs as device}
          <option value={device.name}>{device.name}</option>
        {/each}
      </select>
    </label>
    <label>
      <span class="row">Speaker level <output>{percent(settings.speakerVolume)}</output></span>
      <input type="range" min="0" max="2" step="0.05" bind:value={settings.speakerVolume} />
    </label>

    <div class="field">
      <span>Ringtone</span>
      <div class="ringtone">
        <span class="file" title={settings.ringtone ?? ""}>{ringtoneName}</span>
        <button type="button" disabled={!sip.inTauri} onclick={chooseRingtone}>Choose</button>
        {#if settings.ringtone}
          <button type="button" onclick={() => (settings.ringtone = null)}>Reset</button>
        {/if}
      </div>
    </div>

    <label class="check">
      <input type="checkbox" bind:checked={settings.alwaysOnTop} /> Always on top
    </label>
    {#if storeApp}
      <p>To start Talk SIP with Windows or open phone links with it, use Windows Settings → Apps (Startup, and Default apps).</p>
    {:else}
      <label class="check">
        <input type="checkbox" bind:checked={settings.runAtStartup} /> {startupLabel}
      </label>

      <label class="check">
        <input type="checkbox" bind:checked={settings.handleLinks} /> Open phone links (tel:, sip:) with Talk SIP
      </label>
    {/if}
    <label class="check">
      <input type="checkbox" bind:checked={settings.presence} /> Show whether contacts are online
    </label>

    <h3>Network</h3>
    <label>
      STUN server
      <input bind:value={settings.stunServer} placeholder="None" autocomplete="off" spellcheck="false" />
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={settings.ice} /> Use ICE to get audio through NAT
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={settings.verifyTls} /> Verify the server's TLS certificate
    </label>
    {#if settings.verifyTls !== verifyTlsAtStart}
      <p class="note">Certificate checking changes when Talk SIP is next started.</p>
    {/if}

    {#if codecs.length}
      <h3>Codecs</h3>
      <ul>
        {#each codecs as codec, index (codec.id)}
          <li>
            <label class="check">
              <input type="checkbox" bind:checked={codec.enabled} />
              {codecName(codec.id)}
            </label>
            <button type="button" title="Prefer more" disabled={index === 0} onclick={() => moveCodec(index, -1)}>
              <ChevronUp size={14} />
            </button>
            <button type="button" title="Prefer less" disabled={index === codecs.length - 1} onclick={() => moveCodec(index, 1)}>
              <ChevronDown size={14} />
            </button>
          </li>
        {/each}
      </ul>
      {#if !anyCodec}<p class="note warn">Tick at least one codec.</p>{/if}
    {/if}

    <div class="actions">
      <button type="button" class="ghost" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary" disabled={!anyCodec}>Save</button>
    </div>
  </form>
</div>

<style>
  .row {
    display: flex;
    justify-content: space-between;
  }
  output {
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  input[type="range"] {
    width: 100%;
    margin: 0;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text);
  }
  .field {
    display: grid;
    gap: 4px;
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .ringtone {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .ringtone .file {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ringtone button {
    padding: 4px 10px;
    font-size: 11px;
    font-weight: 600;
    background: none;
    border: 1px solid var(--border);
    border-radius: 999px;
  }
  h3 {
    margin: 6px 0 0;
    padding-top: 8px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
    border-top: 1px solid var(--border);
  }
  .note {
    margin: 0;
    font-size: 11px;
  }
  .note.warn {
    color: var(--danger);
  }
  ul {
    margin: 0;
    padding: 0;
    display: grid;
    gap: 2px;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  li .check {
    flex: 1;
  }
  li button {
    width: 24px;
    height: 22px;
    display: grid;
    place-items: center;
    padding: 0;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 6px;
  }
  li button:hover:not(:disabled) {
    color: var(--text);
    background: var(--key-press);
  }
  .check input {
    width: 15px;
    height: 15px;
    margin: 0;
  }
</style>
