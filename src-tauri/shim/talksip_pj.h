/*
 * Minimal C API over pjsua for Talk SIP.
 *
 * The Rust core links against this instead of binding pjsua directly, so no
 * pjsua struct layout ever crosses the FFI boundary. Every function returns a
 * pj_status_t (0 on success) unless noted; use ts_strerror() for a message.
 */
#ifndef TALKSIP_PJ_H
#define TALKSIP_PJ_H

#ifdef __cplusplus
extern "C" {
#endif

/* For TS_EVENT_TRANSFER, state is 1 when the transfer succeeded, else 0. */
/* TS_EVENT_VOICEMAIL: state is 1 when messages are waiting, code is the
 * number of new ones (0 if the server did not say).
 * TS_EVENT_MESSAGE: remote is the sender, text the body.
 * TS_EVENT_MESSAGE_FAILED: remote is the recipient, code/reason the error. */
enum {
    TS_EVENT_REGISTRATION = 0,
    TS_EVENT_CALL = 1,
    TS_EVENT_TRANSFER = 2,
    TS_EVENT_VOICEMAIL = 3,
    TS_EVENT_MESSAGE = 4,
    TS_EVENT_MESSAGE_FAILED = 5,
    /* remote is the contact, state a TS_PRESENCE_*, reason their note. */
    TS_EVENT_PRESENCE = 6
};
enum { TS_PRESENCE_UNKNOWN = 0, TS_PRESENCE_ONLINE = 1, TS_PRESENCE_OFFLINE = 2 };
enum { TS_REG_UNREGISTERED = 0, TS_REG_REGISTERED = 1, TS_REG_FAILED = 2 };
enum {
    TS_CALL_CALLING = 0,
    TS_CALL_RINGING = 1,
    TS_CALL_INCOMING = 2,
    TS_CALL_ACTIVE = 3,
    TS_CALL_HELD = 4,
    TS_CALL_ENDED = 5
};

typedef struct ts_event {
    int kind;         /* TS_EVENT_* */
    int state;        /* TS_REG_* or TS_CALL_* */
    int call_id;      /* call events only */
    int code;         /* SIP status code, 0 if none */
    int account;      /* account slot the event belongs to, -1 if none */
    char remote[256]; /* call events: remote party as sent by the peer */
    char reason[128]; /* failure or hangup reason, may be empty */
    char text[1024];  /* message events: the text, truncated if longer */
} ts_event;

/* Invoked on pjsip worker threads. Must not block or call back into ts_*. */
typedef void (*ts_event_cb)(const ts_event *event, void *user);

/* verify_tls: refuse TLS servers whose certificate is not trusted by the
 * system or does not match the server name. Fixed until shutdown. */
int ts_init(int null_audio, int verify_tls, ts_event_cb cb, void *user);
void ts_shutdown(void);
/* Bound UDP port of the SIP transport, or 0 if not running. */
int ts_local_port(void);

/* Non-zero if the TLS transport is available. */
int ts_has_tls(void);

/* SRTP modes for ts_register(). */
enum { TS_SRTP_DISABLED = 0, TS_SRTP_OPTIONAL = 1, TS_SRTP_MANDATORY = 2 };

/* Accounts live in slots 0..TS_MAX_ACCOUNTS-1. Registering replaces
 * whatever the slot held; the result arrives as a registration event. */
#define TS_MAX_ACCOUNTS 4
int ts_register(int slot, const char *id, const char *reg_uri,
                const char *username, const char *password, int srtp, int ice);
int ts_unregister(int slot);
/* The account used for outgoing calls and messages. */
int ts_set_default(int slot);

int ts_make_call(const char *uri, int *call_id);
int ts_answer(int call_id);
int ts_hangup(int call_id);
int ts_set_hold(int call_id, int hold);
int ts_dtmf(int call_id, const char *digits);

void ts_set_dnd(int enabled);
void ts_set_auto_answer(int enabled);
/* On by default: an incoming call during another call gets 486 Busy Here. */
void ts_set_single_call(int enabled);

/* Blind transfer: asks the far end of call_id to call uri instead. */
int ts_transfer(int call_id, const char *uri);
/* Attended transfer: connects the far ends of the two calls to each other. */
int ts_transfer_to_call(int call_id, int dest_call_id);
/* Bridges all calls together (resuming held ones), or separates them. */
int ts_set_conference(int enabled);
/* Records the microphone and every call to a WAV file until stopped or
 * until the last call ends. */
int ts_record_start(const char *path);
void ts_record_stop(void);

/* STUN server ("host" or "host:port") used to find the public address for
 * media; an empty string turns STUN off. Takes effect at the next
 * ts_register(). */
int ts_set_stun(const char *server);

/* Codecs, in the order they are offered. Priority 0 means disabled. */
int ts_codec_count(void);
int ts_codec_info(int index, char *id, int len, int *priority);
int ts_codec_set_priority(const char *id, int priority);

/* Sends a text message (SIP MESSAGE). Failures arrive later as
 * TS_EVENT_MESSAGE_FAILED. */
int ts_send_message(const char *uri, const char *text);

/* Contacts whose online status is watched (SIP presence). Results arrive
 * as TS_EVENT_PRESENCE. */
void ts_buddies_clear(void);
int ts_buddy_add(const char *uri);

/* Plays a 16-bit PCM WAV file, looped, instead of the built-in ring.
 * An empty path restores the built-in ring. */
int ts_set_ringtone(const char *path);

/* Audio devices. Indexes are only stable until the device list changes. */
int ts_audio_device_count(void);
/* driver receives the audio backend's name, for example "WMME" or "WASAPI". */
int ts_audio_device_info(int index, char *name, int len, char *driver,
                         int driver_len, int *inputs, int *outputs);
/* Pass -1 for the system default. */
int ts_set_audio_devices(int capture, int playback);
/* Playback device that incoming calls ring on, for example speakers while
 * calls use a headset. -1 rings on the call audio device. */
int ts_set_ring_device(int playback);
/* Non-zero while the separate ring device is open and ringing. */
int ts_ring_device_active(void);
/* 1.0 is unchanged, 0.0 is silent (a mic level of 0 mutes). */
void ts_set_levels(float mic, float speaker);

void ts_strerror(int status, char *buf, int len);

#ifdef __cplusplus
}
#endif

#endif
