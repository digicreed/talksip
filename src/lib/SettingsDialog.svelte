<script lang="ts">
  import { onMount, untrack } from "svelte";
  import * as sip from "$lib/sip";
  import type { AudioDevice, Settings } from "$lib/sip";

  let {
    initial,
    onsave,
    onclose,
  }: {
    initial: Settings;
    onsave: (settings: Settings) => void;
    onclose: () => void;
  } = $props();

  // A copy, so Cancel discards the changes.
  let settings = $state<Settings>({ ...untrack(() => initial) });
  let devices = $state<AudioDevice[]>([]);

  const inputs = $derived(devices.filter((d) => d.input));
  const outputs = $derived(devices.filter((d) => d.output));
  const percent = (level: number) => `${Math.round(level * 100)}%`;

  onMount(async () => {
    if (sip.inTauri) devices = await sip.audioDevices();
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    onsave({ ...settings });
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
      <span class="row">Speaker level <output>{percent(settings.speakerVolume)}</output></span>
      <input type="range" min="0" max="2" step="0.05" bind:value={settings.speakerVolume} />
    </label>

    <label class="check">
      <input type="checkbox" bind:checked={settings.alwaysOnTop} /> Always on top
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={settings.runAtStartup} /> Start with Windows, in the tray
    </label>

    <div class="actions">
      <button type="button" class="ghost" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">Save</button>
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
  .check input {
    width: 15px;
    height: 15px;
    margin: 0;
  }
</style>
