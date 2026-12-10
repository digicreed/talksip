<script lang="ts">
  import "@fontsource-variable/plus-jakarta-sans";
  import "../app.css";
  import { onMount } from "svelte";
  import {
    Clock,
    Delete,
    EllipsisVertical,
    Grip,
    MessageSquare,
    Mic,
    MicOff,
    Pencil,
    Pause,
    Phone,
    PhoneIncoming,
    PhoneMissed,
    PhoneOff,
    PhoneOutgoing,
    Play,
    Plus,
    RotateCcw,
    X,
    Users,
  } from "@lucide/svelte";
  import * as sip from "$lib/sip";
  import * as net from "$lib/net";
  import type { Sample } from "$lib/net";
  import type {
    AccountConfig,
    CallRecord,
    CallState,
    ChatMessage,
    Contact,
    PresenceState,
    RegState,
    Settings,
    SipEvent,
  } from "$lib/sip";
  import ConnectionDialog from "$lib/ConnectionDialog.svelte";
  import ContactDialog from "$lib/ContactDialog.svelte";
  import Chats from "$lib/Chats.svelte";
  import AccountDialog from "$lib/AccountDialog.svelte";
  import AccountsDialog from "$lib/AccountsDialog.svelte";
  import IncomingCall from "$lib/IncomingCall.svelte";
  import ShortcutsDialog from "$lib/ShortcutsDialog.svelte";
  import SettingsDialog from "$lib/SettingsDialog.svelte";

  type Tab = "keypad" | "recents" | "contacts" | "chats";

  const TABS = [
    { id: "keypad", label: "Keypad", icon: Grip },
    { id: "recents", label: "Recents", icon: Clock },
    { id: "contacts", label: "Contacts", icon: Users },
    { id: "chats", label: "Chats", icon: MessageSquare },
  ] as const;
  const KEYS: [string, string][] = [
    ["1", ""], ["2", "ABC"], ["3", "DEF"],
    ["4", "GHI"], ["5", "JKL"], ["6", "MNO"],
    ["7", "PQRS"], ["8", "TUV"], ["9", "WXYZ"],
    ["*", ""], ["0", "+"], ["#", ""],
  ];
  const CALL_LABEL: Record<CallState, string> = {
    calling: "Calling…",
    ringing: "Ringing…",
    incoming: "Incoming call",
    active: "Connected",
    held: "On hold",
    ended: "Ended",
  };
  const REG_LABEL: Record<RegState, string> = {
    unregistered: "Add account",
    registering: "Connecting",
    registered: "Online",
    failed: "Failed",
  };

  let tab = $state<Tab>("keypad");
  let number = $state("");
  let lastDialed = $state("");
  // Saved accounts as the core returns them (no passwords). The first one
  // places outgoing calls; all of them receive.
  let accounts = $state<AccountConfig[]>([]);
  let regs = $state<Record<string, { state: RegState; reason: string | null }>>({});
  const primary = $derived<AccountConfig | null>(accounts[0] ?? null);
  const account = $derived(primary ? sip.aorOf(primary) : "");
  const reg = $derived<RegState>(regs[account]?.state ?? "unregistered");
  const labelOf = (a: AccountConfig) => a.displayName.trim() || a.username.trim();
  const accountLabel = $derived(primary ? labelOf(primary) : "");
  let settings = $state<Settings | null>(null);
  let showSettings = $state(false);
  let showMenu = $state(false);
  let muted = $state(false);
  type Call = { id: number; state: CallState; remote: string; since: number | null; account: string | null };
  // At most two calls: the one in front, and one parked or merged with it.
  let calls = $state<Call[]>([]);
  /** The call the buttons act on: the one not on hold, if there is one. */
  /** A call that arrived while another was in progress. */
  const waiting = $derived(calls.length > 1 ? (calls.find((c) => c.state === "incoming") ?? null) : null);
  const live = $derived(calls.filter((c) => c !== waiting));
  const call = $derived(live.find((c) => c.state !== "held") ?? live.at(-1) ?? null);
  const other = $derived(live.find((c) => c !== call) ?? null);
  /** A call ringing with nothing else going on: it gets the whole window. */
  const ringing = $derived(call?.state === "incoming" && !other ? call : null);
  // Chat messages, oldest first, and how many are unread per peer.
  let messages = $state<ChatMessage[]>([]);
  let unread = $state<Record<string, number>>({});
  let chatPeer = $state<string | null>(null);
  const unreadTotal = $derived(Object.values(unread).reduce((sum, n) => sum + n, 0));
  // Voicemail status per account.
  let voicemail = $state<Record<string, { waiting: boolean; new: number }>>({});
  // Online status per contact number, when the server reports it.
  let presence = $state<Record<string, { state: PresenceState; note: string | null }>>({});
  let notice = $state("");
  /** Typing a number during a call: for a second call, or a transfer target. */
  let entry = $state<"add" | "transfer" | null>(null);
  let conference = $state(false);
  let recording = $state(false);
  let now = $state(Date.now());
  // Finished calls, newest first. Recorded and saved by the core.
  let logs = $state<CallRecord[]>([]);
  let contacts = $state<Contact[]>([]);
  let contactSearch = $state("");
  /** Index into `contacts` being edited, "new" for a new one, or null. */
  let editingContact = $state<number | "new" | null>(null);
  let dnd = $state(false);
  let autoAnswer = $state(false);
  let error = $state("");
  let showAccounts = $state(false);
  let showShortcuts = $state(false);
  let version = $state("");
  let storeApp = $state(false);
  let update = $state<sip.UpdateInfo | null>(null);
  let updating = $state(false);
  /** The account being edited, null for a new one, undefined when closed. */
  let editingAccount = $state<AccountConfig | null | undefined>(undefined);

  // Connection checks: recent results for the internet and for each account's server.
  let netHistory = $state<{ internet: Sample[]; services: Record<string, Sample[]> }>({ internet: [], services: {} });
  let netServers = $state<Record<string, { server: string; resolved: boolean }>>({});
  let netChecking = $state(false);
  let showConnection = $state(false);
  const internet = $derived(net.internetSummary(netHistory.internet));
  const services = $derived(
    accounts.map((a) => {
      const aor = sip.aorOf(a);
      const history = netHistory.services[aor] ?? [];
      return {
        name: labelOf(a),
        server: netServers[aor]?.server ?? a.domain,
        reason: regs[aor]?.reason ?? null,
        history,
        summary: net.serviceSummary(regs[aor]?.state ?? "unregistered", history, netServers[aor]?.resolved ?? true, internet.level),
      };
    }),
  );
  const service = $derived(net.worst(services)?.summary ?? null);
  const netVerdict = $derived(net.verdict(internet, services));

  async function checkConnection() {
    if (netChecking) return;
    netChecking = true;
    try {
      const wasOffline = internet.level === "bad";
      const status = await sip.netProbe();
      netHistory.internet = net.push(netHistory.internet, { ok: status.internet.reachable, ms: status.internet.ms });
      for (const s of status.services) {
        netHistory.services[s.account] = net.push(netHistory.services[s.account], { ok: s.reachable, ms: s.ms });
        netServers[s.account] = { server: s.server, resolved: s.resolved };
      }
      // Back online: sign in again straight away instead of waiting for the next retry.
      const signedOut = accounts.some((a) => regs[sip.aorOf(a)]?.state !== "registered");
      if (wasOffline && status.internet.reachable && signedOut && !calls.length) await registerAll();
    } catch {
      // A failed check says nothing; the next one will.
    } finally {
      netChecking = false;
    }
  }

  const voicemailLabel = $derived.by(() => {
    const boxes = accounts.map((a) => voicemail[sip.aorOf(a)]).filter((v) => v?.waiting);
    const fresh = boxes.reduce((sum, v) => sum + v.new, 0);
    return !boxes.length ? "" : fresh > 0 ? `Voicemail: ${fresh} new` : "New voicemail";
  });
  /** Which line a call is on; only worth showing with several accounts. */
  const lineOf = (c: Call) => {
    const on = accounts.length > 1 ? accounts.find((a) => sip.aorOf(a) === c.account) : undefined;
    return on ? labelOf(on) : "";
  };
  const regLabel = $derived(
    !sip.inTauri ? "Preview" : reg === "registered" ? accountLabel || account.split("@")[0] : REG_LABEL[reg],
  );
  const elapsed = $derived.by(() => {
    if (!call?.since) return "";
    const s = Math.max(0, Math.floor((now - call.since) / 1000));
    return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  });

  const contactNames = $derived(new Map(contacts.map((c) => [c.number, c.name])));
  /** The contact's name if the number is known, otherwise the number. */
  const nameFor = (number: string) => contactNames.get(number) ?? number;
  const shownContacts = $derived.by(() => {
    const query = contactSearch.trim().toLowerCase();
    return contacts
      .map((contact, index) => ({ contact, index }))
      .filter(({ contact }) => `${contact.name} ${contact.number}`.toLowerCase().includes(query))
      .sort((a, b) => a.contact.name.localeCompare(b.contact.name));
  });

  function formatWhen(startedAt: number) {
    const date = new Date(startedAt);
    const time = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const today = date.toDateString() === new Date().toDateString();
    return today ? time : `${date.toLocaleDateString([], { month: "short", day: "numeric" })}, ${time}`;
  }

  function formatDuration(seconds: number) {
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }

  function callSummary(record: CallRecord) {
    if (record.answered) return formatDuration(record.durationSecs);
    return record.direction === "in" ? "Missed" : "No answer";
  }

  // Looking at a conversation marks it read.
  $effect(() => {
    if (tab === "chats" && chatPeer && unread[chatPeer]) delete unread[chatPeer];
  });

  function onChatMessage(message: ChatMessage) {
    messages.push(message);
    if (tab !== "chats" || chatPeer !== message.peer) unread[message.peer] = (unread[message.peer] ?? 0) + 1;
  }

  function sendMessage(peer: string, text: string) {
    run(async () => {
      messages.push(await sip.messageSend(peer, text));
    });
  }

  function deleteChat(peer: string) {
    messages = messages.filter((m) => m.peer !== peer);
    delete unread[peer];
    run(() => sip.messagesClear(peer));
  }

  $effect(() => {
    if (!calls.length) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  function handleEvent(e: SipEvent) {
    if (e.type === "registration") {
      regs[e.account] = { state: e.state, reason: e.reason };
      if (e.reason) {
        const failed = accounts.find((a) => sip.aorOf(a) === e.account);
        // A refused certificate only surfaces as a generic transport failure.
        const tlsHint = failed?.transport === "tls" && settings?.verifyTls && e.reason.includes("(503)");
        const reason = tlsHint ? "TLS certificate not trusted, or server unreachable" : e.reason;
        error = accounts.length > 1 && failed ? `${labelOf(failed)}: ${reason}` : reason;
      }
      return;
    }
    if (e.type === "presence") {
      presence[e.remote] = { state: e.state, note: e.note };
      return;
    }
    if (e.type === "voicemail") {
      voicemail[e.account] = { waiting: e.waiting, new: e.new };
      return;
    }
    if (e.type === "messagefailed") {
      error = `Message to ${nameFor(e.remote)} not delivered: ${e.reason}`;
      return;
    }
    if (e.type === "transfer") {
      if (!e.ok) error = `Transfer failed${e.reason ? `: ${e.reason}` : ""}`;
      return;
    }
    const known = calls.find((c) => c.id === e.id);
    if (e.state === "ended") {
      calls = calls.filter((c) => c.id !== e.id);
      if (calls.length < 2) conference = false;
      if (!calls.length) {
        // The core stops recording by itself when the last call ends.
        recording = false;
        entry = null;
        number = "";
        if (muted) toggleMute();
      }
      return;
    }
    const since = known?.since ?? (e.state === "active" ? (now = Date.now()) : null);
    if (known) Object.assign(known, { state: e.state, remote: e.remote, since });
    else calls.push({ id: e.id, state: e.state, remote: e.remote, since, account: e.account });
    tab = "keypad";
  }

  onMount(() => {
    if (!sip.inTauri) return;
    const unlisten = sip.onEvent(handleEvent);
    const unlistenLog = sip.onCallLogged((record) => logs.unshift(record));
    const unlistenChat = sip.onChatMessage(onChatMessage);
    const unlistenDial = sip.onDialRequest(prefill);
    // Register the saved account only once events can be received.
    unlisten.then(() => run(restore));
    checkConnection();
    const netTimer = setInterval(checkConnection, net.INTERVAL * 1000);
    return () => {
      clearInterval(netTimer);
      unlisten.then((stop) => stop());
      unlistenLog.then((stop) => stop());
      unlistenChat.then((stop) => stop());
      unlistenDial.then((stop) => stop());
    };
  });

  async function restore() {
    settings = await sip.settingsGet();
    logs = await sip.callLogGet();
    contacts = await sip.contactsGet();
    messages = await sip.messagesGet();
    const link = await sip.pendingDialTake();
    if (link) prefill(link);
    accounts = (await sip.accountsGet()).map((a) => ({ ...a, password: "" }));
    await registerAll();
    version = await sip.appVersion();
    storeApp = await sip.isStoreApp();
    // A quiet check at startup; being offline is not worth an error.
    if (!import.meta.env.DEV) update = await sip.updateCheck().catch(() => null);
  }

  function checkForUpdates() {
    run(async () => {
      update = await sip.updateCheck();
      if (!update) notice = "Talk SIP is up to date";
    });
  }

  function installUpdate() {
    if (calls.length || updating) return;
    updating = true;
    run(async () => {
      try {
        // On success the app closes and the new version starts.
        await sip.updateInstall();
      } finally {
        updating = false;
      }
    });
  }

  /** Registers every saved account; one failing does not stop the others. */
  async function registerAll() {
    for (const saved of accounts) {
      try {
        // An empty password tells the core to use the one it has stored.
        await sip.register(saved);
      } catch (e) {
        regs[sip.aorOf(saved)] = { state: "failed", reason: String(e) };
        error = accounts.length > 1 ? `${labelOf(saved)}: ${e}` : String(e);
      }
    }
  }

  /** Puts a number from a phone link in the dialer; the user presses Call. */
  function prefill(target: string) {
    if (calls.length) return;
    tab = "keypad";
    number = target;
  }

  function exportData() {
    run(async () => {
      const path = await sip.exportData();
      if (path) notice = `Saved to ${path.split(/[\\/]/).pop()}`;
    });
  }

  function importData() {
    run(async () => {
      const summary = await sip.importData();
      if (!summary) return;
      const parts = [`${summary.contacts} ${summary.contacts === 1 ? "contact" : "contacts"}`];
      if (summary.settings) parts.push("settings");
      if (summary.accounts) parts.push(`${summary.accounts} ${summary.accounts === 1 ? "account" : "accounts"}`);
      // Pick everything up again, including registering imported accounts.
      await restore();
      notice = `Imported ${parts.join(", ")}`;
    });
  }


  async function run(action: () => Promise<unknown>) {
    error = "";
    notice = "";
    try {
      await action();
    } catch (e) {
      error = String(e);
    }
  }

  /** Keeps only characters a phone keypad can dial. */
  const dialable = (text: string) => text.replace(/[^0-9*#+]/g, "");

  function onNumberInput(e: Event & { currentTarget: HTMLInputElement }) {
    number = dialable(e.currentTarget.value);
    // Write back even when `number` is unchanged, to drop the rejected character.
    e.currentTarget.value = number;
  }

  /** Lets the keyboard and number pad drive the dialer without focusing the field. */
  function onKeydown(e: KeyboardEvent) {
    if (e.ctrlKey && !e.altKey && sip.inTauri) {
      const key = e.key.toLowerCase();
      if (key === "p") {
        e.preventDefault();
        showSettings = !!settings;
      } else if (key === "s") {
        e.preventDefault();
        showShortcuts = !!settings;
      } else if (key === "q") {
        e.preventDefault();
        sip.exitApp();
      }
      return;
    }
    if (e.key === "Escape") {
      showMenu = false;
      cancelEntry();
    }
    if (showConnection || showAccounts || showShortcuts || editingAccount !== undefined || showSettings || editingContact !== null || tab !== "keypad" || e.ctrlKey || e.altKey || e.metaKey) return;
    const typing = e.target instanceof HTMLInputElement;
    if (e.key === "Enter") {
      // Also stops Enter from re-clicking whichever keypad button has focus.
      e.preventDefault();
      if (!call || entry) submitEntry();
      else if (call.state === "incoming") run(() => sip.answer(call!.id));
    } else if (typing) {
      return;
    } else if (dialable(e.key) === e.key && e.key.length === 1) {
      press(e.key);
    } else if (e.key === "Backspace" && (!call || entry)) {
      number = number.slice(0, -1);
    }
  }

  function press(key: string) {
    if (call && !entry) run(() => sip.sendDtmf(call!.id, key));
    else number += key;
  }

  /** Call, add a second call, or transfer, depending on what is being typed. */
  function submitEntry() {
    const target = number.trim();
    if (entry === "transfer" && call && target) {
      const id = call.id;
      cancelEntry();
      run(() => sip.transfer(id, target));
    } else {
      dial();
    }
  }

  function cancelEntry() {
    if (!entry) return;
    entry = null;
    number = "";
  }

  /** With two calls, connects them to each other; with one, asks for a number. */
  function startTransfer() {
    if (!call) return;
    if (other) run(() => sip.transferToCall(other!.id, call!.id));
    else entry = "transfer";
  }

  function merge() {
    conference = true;
    run(() => sip.setConference(true));
  }

  function swap() {
    if (!call || !other || conference) return;
    const [front, parked] = [call.id, other.id];
    run(async () => {
      await sip.setHold(front, true);
      await sip.setHold(parked, false);
    });
  }

  function endCall() {
    // A conference ends for everyone at once.
    const ids = conference ? calls.map((c) => c.id) : [call!.id];
    run(() => Promise.all(ids.map((id) => sip.hangup(id))));
  }

  function toggleRecording() {
    if (recording) {
      recording = false;
      run(() => sip.recordingStop());
      return;
    }
    const d = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const stamp = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}-${pad(d.getMinutes())}-${pad(d.getSeconds())}`;
    run(async () => {
      await sip.recordingStart(`${stamp} ${calls.map((c) => c.remote).join(" + ")}`);
      recording = true;
    });
  }

  function dial(target = number.trim()) {
    if (!target) return;
    run(async () => {
      await sip.makeCall(target);
      lastDialed = target;
      number = "";
      entry = null;
    });
  }

  const connected = $derived(call?.state === "active" || call?.state === "held");

  /** Whether a shortcut can do anything right now. */
  function shortcutReady(s: sip.Shortcut) {
    if (s.action === "call") return !call || (connected && !other);
    if (s.action === "transfer") return connected && !conference;
    return call?.state === "active";
  }

  function runShortcut(s: sip.Shortcut) {
    if (!shortcutReady(s)) return;
    if (s.action === "call") dial(s.number);
    else if (s.action === "transfer") run(() => sip.transfer(call!.id, s.number));
    else run(() => sip.sendDtmf(call!.id, s.number));
  }

  function saveShortcuts(shortcuts: sip.Shortcut[]) {
    showShortcuts = false;
    if (settings) saveSettings({ ...settings, shortcuts });
  }

  function declineWithMessage(c: Call) {
    chatPeer = c.remote;
    tab = "chats";
    run(() => sip.hangup(c.id));
  }

  function openAccounts() {
    if (accounts.length) showAccounts = true;
    else editingAccount = null;
  }

  function saveAccount(config: AccountConfig) {
    const replaces = editingAccount ? sip.aorOf(editingAccount) : null;
    editingAccount = undefined;
    run(async () => {
      try {
        await sip.register(config, replaces);
      } finally {
        // The core is the source of truth for what is saved and in which order.
        accounts = (await sip.accountsGet()).map((a) => ({ ...a, password: "" }));
      }
    });
  }

  function removeAccount() {
    const removed = editingAccount;
    editingAccount = undefined;
    if (!removed) return;
    run(async () => {
      await sip.accountRemove(sip.aorOf(removed));
      accounts = accounts.filter((a) => a !== removed);
      if (!accounts.length) showAccounts = false;
    });
  }

  function selectAccount(chosen: AccountConfig) {
    accounts = [chosen, ...accounts.filter((a) => a !== chosen)];
    run(() => sip.accountSetDefault(sip.aorOf(chosen)));
  }

  function saveSettings(next: Settings) {
    // ICE and STUN are fixed when an account registers.
    const natChanged = !!settings && (settings.ice !== next.ice || settings.stunServer !== next.stunServer);
    showSettings = false;
    settings = next;
    run(async () => {
      await sip.settingsSet(next);
      if (natChanged && !calls.length) await registerAll();
    });
  }

  function toggleAlwaysOnTop() {
    if (settings) saveSettings({ ...settings, alwaysOnTop: !settings.alwaysOnTop });
  }

  function clearLog() {
    logs = [];
    run(() => sip.callLogClear());
  }

  function saveContacts(next: Contact[]) {
    editingContact = null;
    contacts = next;
    run(() => sip.contactsSet(next));
  }

  function saveContact(contact: Contact) {
    const index = editingContact;
    saveContacts(
      typeof index === "number" ? contacts.map((c, i) => (i === index ? contact : c)) : [...contacts, contact],
    );
  }

  function toggleMute() {
    muted = !muted;
    run(() => sip.setMute(muted));
  }

  function menu(action: () => void) {
    showMenu = false;
    action();
  }

  function toggleDnd() {
    dnd = !dnd;
    run(() => sip.setDnd(dnd));
  }

  function toggleAutoAnswer() {
    autoAnswer = !autoAnswer;
    run(() => sip.setAutoAnswer(autoAnswer));
  }
</script>

<svelte:window onkeydown={onKeydown} />

<main>
  <header>
    <img src="/brand/mark.png" alt="" width="26" height="26" />
    <span class="name">Talk SIP</span>
    <span class="product">LITE</span>
    <button class="account" onclick={openAccounts} title={account || "Account settings"}>
      <span class="dot {reg}"></span>{regLabel}
    </button>
    <button class="more" title="Menu" aria-expanded={showMenu} onclick={() => (showMenu = !showMenu)}>
      <EllipsisVertical size={16} />
    </button>
    {#if showMenu}
      <button class="scrim" aria-label="Close menu" onclick={() => (showMenu = false)}></button>
      <div class="menu" role="menu">
        <button role="menuitem" onclick={() => menu(openAccounts)}>
          {accounts.length ? "Accounts" : "Add account"}
        </button>
        <button role="menuitem" disabled={!settings} onclick={() => menu(() => (showSettings = true))}>
          Settings <kbd>Ctrl+P</kbd>
        </button>
        <button role="menuitem" disabled={!settings} onclick={() => menu(() => (showShortcuts = true))}>
          Shortcuts <kbd>Ctrl+S</kbd>
        </button>
        <button role="menuitem" disabled={!sip.inTauri} onclick={() => menu(() => run(() => sip.recordingsOpen()))}>
          Recordings
        </button>
        <button role="menuitemcheckbox" aria-checked={!!settings?.alwaysOnTop} disabled={!settings} onclick={() => menu(toggleAlwaysOnTop)}>
          Always on top <kbd>{settings?.alwaysOnTop ? "On" : "Off"}</kbd>
        </button>
        {#if storeApp}
          <button role="menuitem" disabled title="Updated by the Microsoft Store">Version <kbd>{version}</kbd></button>
        {:else}
          <button role="menuitem" disabled={!sip.inTauri} onclick={() => menu(checkForUpdates)}>
            Check for updates <kbd>{version}</kbd>
          </button>
        {/if}
        <button role="menuitem" disabled={!sip.inTauri} onclick={() => menu(exportData)}>Export…</button>
        <button role="menuitem" disabled={!sip.inTauri} onclick={() => menu(importData)}>Import…</button>
        <hr />
        <button role="menuitem" disabled={!sip.inTauri} onclick={() => menu(() => sip.exitApp())}>
          Exit <kbd>Ctrl+Q</kbd>
        </button>
      </div>
    {/if}
  </header>

  {#if sip.inTauri && !ringing}
    <button class="net" title={netVerdict} onclick={() => (showConnection = true)}>
      <span><i class="led {internet.level}"></i>Internet <b class={internet.level}>{internet.label}</b>{#if internet.ms !== null && internet.label !== "Unstable"}<small>{internet.ms} ms</small>{/if}</span>
      <span><i class="led {service?.level ?? 'unknown'}"></i>Service <b class={service?.level ?? "unknown"}>{service?.label ?? "No account"}</b></span>
    </button>
  {/if}
  {#if update && !calls.length}
    <div class="update">
      <span>{updating ? `Installing ${update.version}…` : `Version ${update.version} is available`}</span>
      {#if !updating}
        <button onclick={installUpdate}>Update</button>
        <button class="later" title="Not now" onclick={() => (update = null)}>Later</button>
      {/if}
    </div>
  {/if}
  {#if ringing}
    <IncomingCall
      name={nameFor(ringing.remote)}
      number={ringing.remote}
      line={lineOf(ringing)}
      onanswer={() => run(() => sip.answer(ringing.id))}
      ondecline={() => run(() => sip.hangup(ringing.id))}
      onmessage={() => declineWithMessage(ringing)}
    />
  {:else if tab === "keypad"}
    <section class="keypad">
      <div class="display">
        {#if call && !entry}
          <div class="remote" class:small={!!other}>
            {nameFor(call.remote)}{#if conference && other}{" + "}{nameFor(other.remote)}{/if}
          </div>
          <div class="state {call.state}">
            {conference ? "Conference" : CALL_LABEL[call.state]}{#if !conference && lineOf(call)}{" · "}{lineOf(call)}{/if}{#if elapsed}<span class="timer">{elapsed}</span>{/if}
            {#if recording}<span class="rec">REC</span>{/if}
          </div>
          {#if waiting}
            <div class="waiting">
              <span>{nameFor(waiting.remote)} is calling{lineOf(waiting) ? ` · ${lineOf(waiting)}` : ""}</span>
              <button class="yes" title="Answer; the current call is put on hold" onclick={() => run(() => sip.answer(waiting!.id))}>Answer</button>
              <button class="no" onclick={() => run(() => sip.hangup(waiting!.id))}>Decline</button>
            </div>
          {:else if other && !conference}
            <button class="parked" title="Switch to this call" onclick={swap}>
              {nameFor(other.remote)} · {CALL_LABEL[other.state]} · Swap
            </button>
          {/if}
        {:else}
          <input
            value={number}
            oninput={onNumberInput}
            inputmode="tel"
            placeholder={entry === "transfer" ? "Transfer to" : entry === "add" ? "Number to add" : "Enter number"}
            aria-label="Number to dial"
            spellcheck="false"
          />
          <div class="state" class:error={!!error}>
            {error || (entry && call ? `${nameFor(call.remote)} stays on the line` : notice ? notice : dnd ? "Do Not Disturb is on" : voicemailLabel || " ")}
          </div>
        {/if}
      </div>

      {#if settings?.shortcuts.length}
        <div class="shortcuts">
          {#each settings.shortcuts as shortcut}
            <button
              disabled={!shortcutReady(shortcut)}
              title={`${shortcut.action === "call" ? "Call" : shortcut.action === "transfer" ? "Transfer to" : "Send"} ${shortcut.number}`}
              onclick={() => runShortcut(shortcut)}
            >
              {shortcut.label}
            </button>
          {/each}
        </div>
      {/if}

      <div class="pad">
        {#each KEYS as [digit, letters]}
          <button class="key" onclick={() => press(digit)}>
            <span class="digit">{digit}</span>
            <span class="letters">{letters}</span>
          </button>
        {/each}
      </div>

      <div class="actions">
        {#if call && entry}
          <button class="round" title="Cancel" onclick={cancelEntry}><X size={18} /></button>
          <button class="main" disabled={!number.trim()} onclick={submitEntry}>
            <Phone size={18} /> {entry === "transfer" ? "Transfer" : "Call"}
          </button>
          <button class="round" title="Delete" disabled={!number} onclick={() => (number = number.slice(0, -1))}>
            <Delete size={18} />
          </button>
        {:else if call}
          {#if call.state === "incoming"}
            <button class="round danger" title="Decline" onclick={() => run(() => sip.hangup(call!.id))}>
              <PhoneOff size={18} />
            </button>
            <button class="main" onclick={() => run(() => sip.answer(call!.id))}>
              <Phone size={18} /> Answer
            </button>
            <span class="round spacer"></span>
          {:else}
            <button
              class="round"
              class:on={call.state === "held"}
              title={call.state === "held" ? "Resume" : "Hold"}
              disabled={conference || (call.state !== "active" && call.state !== "held")}
              onclick={() => run(() => sip.setHold(call!.id, call!.state === "active"))}
            >
              {#if call.state === "held"}<Play size={18} />{:else}<Pause size={18} />{/if}
            </button>
            <button class="main danger" onclick={endCall}>
              <PhoneOff size={18} /> End
            </button>
            <button
              class="round"
              class:on={muted}
              title={muted ? "Unmute" : "Mute"}
              disabled={call.state !== "active" && call.state !== "held"}
              onclick={toggleMute}
            >
              {#if muted}<MicOff size={18} />{:else}<Mic size={18} />{/if}
            </button>
          {/if}
        {:else}
          <button class="round" title="Redial" disabled={!lastDialed} onclick={() => dial(lastDialed)}>
            <RotateCcw size={18} />
          </button>
          <button class="main" disabled={!number.trim()} onclick={() => dial()}>
            <Phone size={18} /> Call
          </button>
          <button class="round" title="Delete" disabled={!number} onclick={() => (number = number.slice(0, -1))}>
            <Delete size={18} />
          </button>
        {/if}
      </div>

      <div class="chips">
        {#if call && call.state !== "incoming"}
          {@const connected = call.state === "active" || call.state === "held"}
          {#if other}
            <button class:on={conference} disabled={conference} title="Join both calls into a conference" onclick={merge}>
              Merge
            </button>
          {:else}
            <button class:on={entry === "add"} disabled={!connected || !!waiting} title="Call someone else; this call is put on hold" onclick={() => (entry = entry === "add" ? null : "add")}>
              Add
            </button>
          {/if}
          <button
            class:on={entry === "transfer"}
            disabled={!connected || conference}
            title={other ? "Connect the two callers to each other" : "Transfer this call"}
            onclick={startTransfer}
          >
            Transfer
          </button>
          <button class:on={recording} class:recording disabled={!connected} title={recording ? "Stop recording" : "Record this call"} onclick={toggleRecording}>
            Rec
          </button>
          <button class:on={dnd} title="Do Not Disturb" onclick={toggleDnd}>DND</button>
        {:else}
          <button class:on={dnd} title="Do Not Disturb" onclick={toggleDnd}>DND</button>
          <button class:on={autoAnswer} title="Auto Answer" onclick={toggleAutoAnswer}>Auto</button>
        {/if}
      </div>
    </section>
  {:else if tab === "recents"}
    <section class="list">
      {#if logs.length}
        <div class="toolbar">
          <span>{logs.length} {logs.length === 1 ? "call" : "calls"}</span>
          <button onclick={clearLog}>Clear</button>
        </div>
      {/if}
      {#each logs as record}
        {@const missed = !record.answered && record.direction === "in"}
        <button class="item" onclick={() => dial(record.remote)} disabled={!!call} title="Call back">
          <span class="badge" class:in={record.direction === "in" && !missed} class:missed>
            {#if missed}
              <PhoneMissed size={14} />
            {:else if record.direction === "out"}
              <PhoneOutgoing size={14} />
            {:else}
              <PhoneIncoming size={14} />
            {/if}
          </span>
          <span class="who">
            <span class="title" class:missed>{nameFor(record.remote)}</span>
            <span class="sub">{callSummary(record)}</span>
          </span>
          <time>{formatWhen(record.startedAt)}</time>
        </button>
      {:else}
        <div class="empty"><Clock size={26} /><p>No calls yet</p></div>
      {/each}
    </section>
  {:else if tab === "chats"}
    <Chats
      {messages}
      {unread}
      bind:peer={chatPeer}
      {nameFor}
      onsend={sendMessage}
      ondelete={deleteChat}
      oncall={(peer) => dial(peer)}
    />
  {:else}
    <section class="list">
      <div class="toolbar">
        <input bind:value={contactSearch} placeholder="Search contacts" aria-label="Search contacts" spellcheck="false" />
        <button class="add" title="New contact" onclick={() => (editingContact = "new")}><Plus size={16} /></button>
      </div>
      {#each shownContacts as { contact, index }}
        {@const status = presence[contact.number]}
        <div class="item">
          <button class="open" onclick={() => dial(contact.number)} disabled={!!call} title="Call">
            <span class="badge in">
              {contact.name.charAt(0).toUpperCase()}
              {#if status && status.state !== "unknown"}
                <span class="presence {status.state}" title={status.note || status.state}></span>
              {/if}
            </span>
            <span class="who">
              <span class="title">{contact.name}</span>
              <span class="sub">{contact.number}{#if status?.note}{" · "}{status.note}{/if}</span>
            </span>
          </button>
          <button class="edit" title="Edit" onclick={() => (editingContact = index)}><Pencil size={14} /></button>
        </div>
      {:else}
        <div class="empty">
          <Users size={26} />
          <p>{contacts.length ? "No matching contacts" : "No contacts yet"}</p>
        </div>
      {/each}
    </section>
  {/if}

  <nav>
    {#each TABS as t}
      <button class:selected={tab === t.id} onclick={() => (tab = t.id)}>
        <t.icon size={17} />
        {t.label}
        {#if t.id === "chats" && unreadTotal}<span class="count">{unreadTotal}</span>{/if}
      </button>
    {/each}
  </nav>
</main>

{#if showConnection}
  <ConnectionDialog
    verdict={netVerdict}
    internet={{ summary: internet, history: netHistory.internet }}
    {services}
    checking={netChecking}
    oncheck={checkConnection}
    onclose={() => (showConnection = false)}
  />
{/if}
{#if showShortcuts && settings}
  <ShortcutsDialog initial={settings.shortcuts} onsave={saveShortcuts} onclose={() => (showShortcuts = false)} />
{/if}
{#if showAccounts && editingAccount === undefined}
  <AccountsDialog
    {accounts}
    {regs}
    max={sip.MAX_ACCOUNTS}
    onselect={selectAccount}
    onedit={(a) => (editingAccount = a)}
    onadd={() => (editingAccount = null)}
    onclose={() => (showAccounts = false)}
  />
{/if}
{#if editingAccount !== undefined}
  <AccountDialog
    initial={editingAccount}
    onsave={saveAccount}
    onremove={removeAccount}
    onclose={() => (editingAccount = undefined)}
  />
{/if}
{#if editingContact !== null}
  <ContactDialog
    initial={typeof editingContact === "number" ? contacts[editingContact] : null}
    onsave={saveContact}
    onremove={() => saveContacts(contacts.filter((_, i) => i !== editingContact))}
    onclose={() => (editingContact = null)}
  />
{/if}
{#if showSettings && settings}
  <SettingsDialog initial={settings} {storeApp} onsave={saveSettings} onclose={() => (showSettings = false)} />
{/if}

<style>
  main {
    height: 100vh;
    display: flex;
    flex-direction: column;
  }

  header {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 6px 6px 14px;
  }
  .more {
    flex: none;
    width: 26px;
    height: 28px;
    display: grid;
    place-items: center;
    padding: 0;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 8px;
  }
  .more:hover {
    color: var(--text);
    background: var(--key-press);
  }
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 4;
    background: none;
    border: none;
    cursor: default;
  }
  .menu {
    position: absolute;
    top: 42px;
    right: 8px;
    z-index: 5;
    min-width: 188px;
    padding: 5px;
    display: grid;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 12px;
    box-shadow: 0 10px 28px -8px rgb(0 0 0 / 0.35);
  }
  .menu button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 7px 9px;
    font-size: 12.5px;
    font-weight: 500;
    text-align: left;
    background: none;
    border: none;
    border-radius: 8px;
  }
  .menu button:hover:not(:disabled) {
    background: var(--key-press);
  }
  .menu kbd {
    font: inherit;
    font-size: 10.5px;
    color: var(--muted);
  }
  .menu hr {
    width: 100%;
    margin: 4px 0;
    border: none;
    border-top: 1px solid var(--border);
  }
  header img {
    display: block;
    margin-right: 1px;
  }
  .name {
    font-size: 15px;
    font-weight: 800;
    letter-spacing: -0.01em;
  }
  .product {
    padding: 1px 5px;
    font-size: 9px;
    font-weight: 800;
    letter-spacing: 0.08em;
    color: var(--accent-deep);
    background: var(--accent-soft);
    border-radius: 4px;
  }
  .account {
    max-width: 118px;
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px 5px 8px;
    overflow: hidden;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 999px;
    box-shadow: var(--shadow);
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
  }
  .dot.registered {
    background: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .dot.registering {
    background: var(--warn);
  }
  .dot.failed {
    background: var(--danger);
  }

  section {
    flex: 1;
    min-height: 0;
  }
  .keypad {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 0 14px 10px;
  }

  .display {
    height: 74px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    text-align: center;
  }
  .display input,
  .remote {
    width: 100%;
    padding: 0;
    overflow: hidden;
    font-size: 27px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.01em;
    text-align: center;
    text-overflow: ellipsis;
    white-space: nowrap;
    background: none;
    border: none;
    outline: none;
    user-select: text;
  }
  .display input::placeholder {
    font-size: 17px;
    font-weight: 500;
    color: var(--muted);
    opacity: 0.7;
  }
  .state {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
  }
  .state.active,
  .state.incoming {
    color: var(--accent);
  }
  .state.held {
    color: var(--warn);
  }
  .remote.small {
    font-size: 19px;
  }
  .rec {
    margin-left: 6px;
    color: var(--danger);
  }
  .parked {
    align-self: center;
    max-width: 100%;
    padding: 1px 8px;
    overflow: hidden;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--warn);
    text-overflow: ellipsis;
    white-space: nowrap;
    background: none;
    border: 1px solid var(--border);
    border-radius: 999px;
  }
  .waiting {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent);
  }
  .waiting span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .waiting button {
    flex: none;
    padding: 1px 8px;
    font-size: 10.5px;
    font-weight: 700;
    color: #fff;
    border: none;
    border-radius: 999px;
  }
  .waiting .yes {
    background: var(--accent);
  }
  .waiting .no {
    background: var(--danger);
  }
  .state.error {
    color: var(--danger);
  }
  .timer {
    margin-left: 6px;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }

  .pad {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 7px;
  }
  .key {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 0;
    background: var(--key);
    border: 1px solid var(--border);
    border-radius: 14px;
    box-shadow: var(--shadow);
    transition:
      background 0.08s,
      transform 0.08s;
  }
  .key:hover {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  }
  .key:active {
    background: var(--key-press);
    transform: scale(0.97);
  }
  .digit {
    font-size: 21px;
    font-weight: 600;
    line-height: 1.1;
  }
  .letters {
    height: 11px;
    font-size: 8.5px;
    font-weight: 700;
    letter-spacing: 0.14em;
    color: var(--muted);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .round {
    flex: none;
    width: 46px;
    height: 46px;
    display: grid;
    place-items: center;
    padding: 0;
    color: var(--text);
    background: var(--key);
    border: 1px solid var(--border);
    border-radius: 50%;
  }
  .round.spacer {
    visibility: hidden;
  }
  .round.on {
    color: var(--warn);
    border-color: var(--warn);
  }
  .round.danger {
    color: #fff;
    background: var(--danger);
    border-color: var(--danger);
  }
  .main {
    flex: 1;
    height: 46px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    font-size: 14px;
    font-weight: 700;
    color: #fff;
    background: var(--brand-gradient);
    border: none;
    border-radius: 999px;
    box-shadow: 0 6px 16px -6px rgb(0 155 99 / 0.6);
  }
  .main.danger {
    background: var(--danger);
    box-shadow: 0 6px 16px -6px rgb(229 72 77 / 0.6);
  }
  .main:disabled {
    box-shadow: none;
  }
  .main:active:not(:disabled) {
    transform: scale(0.98);
  }

  .net {
    display: grid;
    flex: none;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    padding: 4px 8px;
    margin: 0 14px 4px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--muted);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 9px;
  }
  .net:hover {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  }
  .net span {
    display: flex;
    gap: 5px;
    align-items: center;
    justify-content: center;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .net b {
    overflow: hidden;
    font-weight: 700;
    color: var(--text);
    text-overflow: ellipsis;
  }
  .net b.fair {
    color: var(--warn);
  }
  .net b.bad {
    color: var(--danger);
  }
  .net small {
    font-size: 10px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .update {
    display: flex;
    flex: none;
    gap: 8px;
    align-items: center;
    padding: 6px 14px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-deep);
    background: var(--accent-soft);
  }
  .update span {
    flex: 1;
  }
  .update button {
    padding: 3px 10px;
    font-size: 11px;
    font-weight: 700;
    color: #fff;
    background: var(--accent);
    border: none;
    border-radius: 999px;
  }
  .update .later {
    color: var(--accent-deep);
    background: none;
  }
  .shortcuts {
    display: flex;
    flex: none;
    gap: 6px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .shortcuts button {
    flex: none;
    max-width: 120px;
    height: 28px;
    padding: 0 12px;
    overflow: hidden;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-deep);
    text-overflow: ellipsis;
    white-space: nowrap;
    background: var(--accent-soft);
    border: none;
    border-radius: 999px;
  }
  .shortcuts button:disabled {
    color: var(--muted);
    background: var(--key-press);
    opacity: 0.7;
  }
  .chips {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    gap: 6px;
  }
  .chips button.on.recording {
    color: #fff;
    background: var(--danger);
  }
  .chips button {
    height: 26px;
    padding: 0;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    color: var(--muted);
    background: none;
    border: 1px solid var(--border);
    border-radius: 999px;
  }
  .chips button.on {
    color: var(--accent-deep);
    background: var(--accent-soft);
    border-color: transparent;
  }

  nav {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    padding: 4px 4px 6px;
    background: var(--surface);
    border-top: 1px solid var(--border);
  }
  nav button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 5px 0 3px;
    font-size: 10px;
    font-weight: 600;
    color: var(--muted);
    background: none;
    border: none;
    border-radius: 10px;
  }
  nav button {
    position: relative;
  }
  nav .count {
    position: absolute;
    top: 4px;
    left: calc(50% + 6px);
  }
  nav button.selected {
    color: var(--accent);
  }

  @media (prefers-color-scheme: dark) {
    .product,
    .chips button.on,
    .badge.in {
      color: var(--accent);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .key,
    .main {
      transition: none;
      transform: none;
    }
  }
</style>
