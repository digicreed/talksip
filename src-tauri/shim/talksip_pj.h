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

enum { TS_EVENT_REGISTRATION = 0, TS_EVENT_CALL = 1 };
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
    char remote[256]; /* call events: remote party as sent by the peer */
    char reason[128]; /* failure or hangup reason, may be empty */
} ts_event;

/* Invoked on pjsip worker threads. Must not block or call back into ts_*. */
typedef void (*ts_event_cb)(const ts_event *event, void *user);

int ts_init(int null_audio, ts_event_cb cb, void *user);
void ts_shutdown(void);
/* Bound UDP port of the SIP transport, or 0 if not running. */
int ts_local_port(void);

/* Non-zero if the TLS transport is available. */
int ts_has_tls(void);

/* SRTP modes for ts_register(). */
enum { TS_SRTP_DISABLED = 0, TS_SRTP_OPTIONAL = 1, TS_SRTP_MANDATORY = 2 };

/* Replaces any existing account. Result arrives as a registration event. */
int ts_register(const char *id, const char *reg_uri, const char *username,
                const char *password, int srtp);
int ts_unregister(void);

int ts_make_call(const char *uri, int *call_id);
int ts_answer(int call_id);
int ts_hangup(int call_id);
int ts_set_hold(int call_id, int hold);
int ts_dtmf(int call_id, const char *digits);

void ts_set_dnd(int enabled);
void ts_set_auto_answer(int enabled);
/* On by default: an incoming call during another call gets 486 Busy Here. */
void ts_set_single_call(int enabled);

/* Audio devices. Indexes are only stable until the device list changes. */
int ts_audio_device_count(void);
int ts_audio_device_info(int index, char *name, int len, int *inputs,
                         int *outputs);
/* Pass -1 for the system default. */
int ts_set_audio_devices(int capture, int playback);
/* 1.0 is unchanged, 0.0 is silent (a mic level of 0 mutes). */
void ts_set_levels(float mic, float speaker);

void ts_strerror(int status, char *buf, int len);

#ifdef __cplusplus
}
#endif

#endif
