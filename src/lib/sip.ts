// Typed bridge to the Rust SIP core (src-tauri/src/commands.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Transport = "udp" | "tcp" | "tls";
export type MediaEncryption = "disabled" | "optional" | "mandatory";
export type RegState = "unregistered" | "registering" | "registered" | "failed";
export type PresenceState = "unknown" | "online" | "offline";
export type CallState = "calling" | "ringing" | "incoming" | "active" | "held" | "ended";

export interface AccountConfig {
  displayName: string;
  username: string;
  domain: string;
  password: string;
  transport: Transport;
  mediaEncryption: MediaEncryption;
}

export type SipEvent =
  | { type: "registration"; state: RegState; account: string; reason: string | null }
  | { type: "call"; id: number; state: CallState; remote: string; account: string | null }
  | { type: "transfer"; id: number; ok: boolean; reason: string | null }
  | { type: "voicemail"; account: string; waiting: boolean; new: number }
  | { type: "presence"; remote: string; state: PresenceState; note: string | null }
  | { type: "messagefailed"; remote: string; reason: string };

/** False when the UI is opened in a plain browser instead of the Tauri window. */
export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const onEvent = (handler: (event: SipEvent) => void): Promise<UnlistenFn> =>
  listen<SipEvent>("sip-event", (e) => handler(e.payload));

/** Address of record, as the core identifies an account: user@domain. */
export const aorOf = (account: Pick<AccountConfig, "username" | "domain">) =>
  `${account.username.trim()}@${account.domain.trim()}`;
/** The core supports this many accounts at once. */
export const MAX_ACCOUNTS = 4;
/** Saves and registers an account. `replaces` is its address before editing, if any. */
export const register = (account: AccountConfig, replaces: string | null = null) =>
  invoke<void>("sip_register", { account, replaces });
export const makeCall = (target: string) => invoke<number>("sip_make_call", { target });
export const answer = (id: number) => invoke<void>("sip_answer", { id });
export const hangup = (id: number) => invoke<void>("sip_hangup", { id });
export const setHold = (id: number, hold: boolean) => invoke<void>("sip_set_hold", { id, hold });
export const sendDtmf = (id: number, digits: string) => invoke<void>("sip_send_dtmf", { id, digits });
export const setDnd = (enabled: boolean) => invoke<void>("set_dnd", { enabled });
export const setAutoAnswer = (enabled: boolean) => invoke<void>("set_auto_answer", { enabled });

export interface AudioDevice {
  name: string;
  input: boolean;
  output: boolean;
}

export interface Settings {
  /** Device names; null is the system default. */
  micDevice: string | null;
  speakerDevice: string | null;
  /** Output that incoming calls ring on; null rings on the speaker device. */
  ringDevice: string | null;
  /** 1 is unchanged; the sliders offer 0 to 2. */
  micVolume: number;
  speakerVolume: number;
  alwaysOnTop: boolean;
  runAtStartup: boolean;
  /** Refuse TLS servers with an untrusted certificate. Read at startup. */
  verifyTls: boolean;
  /** "host" or "host:port"; empty for none. */
  stunServer: string;
  ice: boolean;
  /** Enabled codec ids, preferred first; empty keeps the engine's defaults. */
  codecs: string[];
  /** Path of a WAV file to ring with; null for the built-in ring. */
  ringtone: string | null;
  /** Watch contacts' online status. */
  presence: boolean;
  /** Open tel: and sip: links with Talk SIP. */
  handleLinks: boolean;
  /** One-click buttons shown on the keypad. */
  shortcuts: Shortcut[];
}

export interface Shortcut {
  label: string;
  /** A number or address; for "dtmf", the tones to send. */
  number: string;
  action: "call" | "transfer" | "dtmf";
}

export interface ImportSummary {
  /** Contacts added or updated. */
  contacts: number;
  /** Accounts added or updated. */
  accounts: number;
  settings: boolean;
}

export interface UpdateInfo {
  version: string;
  notes: string | null;
}

export interface NetStatus {
  /** Whether the internet answers at all, and how fast. */
  internet: { reachable: boolean; ms: number | null };
  /** The same for each saved account's server. */
  services: { account: string; server: string; resolved: boolean; reachable: boolean; ms: number | null }[];
}
/** Checks the internet and each account's server once. */
export const netProbe = () => invoke<NetStatus>("net_probe");

/** True for the Microsoft Store build, where Windows handles updates, startup and links. */
export const isStoreApp = () => invoke<boolean>("is_store_app");
export const appVersion = () => invoke<string>("app_version");
/** The newer version on offer, or null when up to date. */
export const updateCheck = () => invoke<UpdateInfo | null>("update_check");
/** Downloads and installs the update, then restarts the app. */
export const updateInstall = () => invoke<void>("update_install");

/** What to dial from a phone link the app was started with, once. */
export const pendingDialTake = () => invoke<string | null>("pending_dial_take");
/** A phone link was opened while the app was running. */
export const onDialRequest = (handler: (target: string) => void): Promise<UnlistenFn> =>
  listen<string>("dial-request", (e) => handler(e.payload));
/** Saves settings, contacts and the account (no password) to a file; null when cancelled. */
export const exportData = () => invoke<string | null>("export_data");
/** Loads a backup file; null when cancelled. */
export const importData = () => invoke<ImportSummary | null>("import_data");

export interface ChatMessage {
  /** The other party: a number or SIP address. */
  peer: string;
  outgoing: boolean;
  text: string;
  /** Unix time in milliseconds. */
  at: number;
}

/** Every saved chat message, oldest first. */
export const messagesGet = () => invoke<ChatMessage[]>("messages_get");
/** Sends and saves a text message; resolves to the saved message. */
export const messageSend = (peer: string, text: string) => invoke<ChatMessage>("message_send", { peer, text });
export const messagesClear = (peer: string) => invoke<void>("messages_clear", { peer });
export const onChatMessage = (handler: (message: ChatMessage) => void): Promise<UnlistenFn> =>
  listen<ChatMessage>("chat-message", (e) => handler(e.payload));
/** Opens a file dialog for a WAV ringtone; null when cancelled. */
export const ringtonePick = () => invoke<string | null>("ringtone_pick");

export interface Codec {
  /** For example "PCMU/8000/1". */
  id: string;
  enabled: boolean;
}

/** Every codec in the order it is offered, disabled ones last. */
export const codecs = () => invoke<Codec[]>("codecs");

/** The saved accounts, the outgoing one first. The core never returns passwords. */
export const accountsGet = () => invoke<Omit<AccountConfig, "password">[]>("accounts_get");
export const accountRemove = (account: string) => invoke<void>("account_remove", { account });
/** Chooses the account that places calls and sends messages. */
export const accountSetDefault = (account: string) => invoke<void>("account_set_default", { account });
export const setMute = (muted: boolean) => invoke<void>("set_mute", { muted });
export const audioDevices = () => invoke<AudioDevice[]>("audio_devices");
export const settingsGet = () => invoke<Settings>("settings_get");
export const settingsSet = (settings: Settings) => invoke<void>("settings_set", { settings });
export const exitApp = () => invoke<void>("exit_app");

export interface CallRecord {
  remote: string;
  direction: "in" | "out";
  /** Unix time in milliseconds. */
  startedAt: number;
  /** False for a missed incoming call or an unanswered outgoing one. */
  answered: boolean;
  durationSecs: number;
}

export interface Contact {
  name: string;
  /** A number, or a full SIP address. */
  number: string;
}

export const callLogGet = () => invoke<CallRecord[]>("call_log_get");
export const callLogClear = () => invoke<void>("call_log_clear");
export const onCallLogged = (handler: (record: CallRecord) => void): Promise<UnlistenFn> =>
  listen<CallRecord>("call-logged", (e) => handler(e.payload));
export const contactsGet = () => invoke<Contact[]>("contacts_get");
export const contactsSet = (contacts: Contact[]) => invoke<void>("contacts_set", { contacts });

/** Blind transfer of a call to a number or SIP address. */
export const transfer = (id: number, target: string) => invoke<void>("sip_transfer", { id, target });
/** Attended transfer: connects the far ends of two calls to each other. */
export const transferToCall = (id: number, to: number) => invoke<void>("sip_transfer_to_call", { id, to });
export const setConference = (enabled: boolean) => invoke<void>("sip_set_conference", { enabled });
/** Starts recording; resolves to the path of the WAV file. */
export const recordingStart = (name: string) => invoke<string>("recording_start", { name });
export const recordingStop = () => invoke<void>("recording_stop");
export const recordingsOpen = () => invoke<void>("recordings_open");
