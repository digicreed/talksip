#include <stdlib.h>
#include <string.h>
#include "talksip_pj.h"

#include <pjsua-lib/pjsua.h>

#if defined(_MSC_VER)
#  define TS_THREAD_LOCAL __declspec(thread)
#else
#  define TS_THREAD_LOCAL __thread
#endif

static ts_event_cb g_cb;
static void *g_user;
static pj_bool_t g_running;
static pj_bool_t g_has_tls;
static volatile int g_dnd;
static volatile int g_auto_answer;
static volatile int g_single_call = 1;
static pjsua_transport_id g_udp = PJSUA_INVALID_ID;
static pjsua_acc_id g_local_acc = PJSUA_INVALID_ID;
static pjsua_acc_id g_accs[TS_MAX_ACCOUNTS] = {PJSUA_INVALID_ID, PJSUA_INVALID_ID,
                                               PJSUA_INVALID_ID, PJSUA_INVALID_ID};
/* Slot used for outgoing calls and messages, -1 when no account exists. */
static int g_default = -1;

/* Locally generated tones, mixed into the sound device while a call rings. */
typedef struct ts_tone {
    pjmedia_port *port;
    pjsua_conf_port_id slot;
    pj_bool_t playing;
} ts_tone;

static pj_bool_t g_conference;
static pj_bool_t g_use_stun;
static pjsua_recorder_id g_rec = PJSUA_INVALID_ID;
static pj_pool_t *g_pool;
static ts_tone g_ringback = {NULL, PJSUA_INVALID_ID, PJ_FALSE}; /* outgoing */
static ts_tone g_ring = {NULL, PJSUA_INVALID_ID, PJ_FALSE};     /* incoming */
/* A soft beep for a call that arrives while another is in progress. */
static ts_tone g_waiting = {NULL, PJSUA_INVALID_ID, PJ_FALSE};
/* Optional WAV file that replaces g_ring. */
static pjsua_player_id g_ring_player = PJSUA_INVALID_ID;
static pj_bool_t g_ring_player_on;
/* Separate ring device: its own sound port, open only while ringing, fed
 * by its own copy of the ring so the call audio bridge is not involved. */
static int g_ring_dev = -1;
static char g_ring_path[520];
static pj_pool_t *g_ringdev_pool;
static pjmedia_snd_port *g_ringdev_snd;
static pjmedia_port *g_ringdev_src;

/* pjlib requires every thread that calls it to be registered first. */
static void ensure_thread(void)
{
    static TS_THREAD_LOCAL pj_thread_desc desc;
    static TS_THREAD_LOCAL pj_thread_t *thread;

    if (g_running && !pj_thread_is_registered()) {
        pj_bzero(desc, sizeof(desc));
        pj_thread_register("talksip", desc, &thread);
    }
}

static void copy_pj_str(char *dst, int cap, const pj_str_t *src)
{
    int len = (int)src->slen;
    if (len < 0)
        len = 0;
    if (len > cap - 1)
        len = cap - 1;
    if (len > 0)
        pj_memcpy(dst, src->ptr, len);
    dst[len] = '\0';
}

static pj_status_t tone_create(ts_tone *tone, const char *label,
                               const pjsua_media_config *mc, int freq1,
                               int freq2, int on_msec, int off_msec,
                               unsigned count, int pause_msec)
{
    pjmedia_tone_desc desc[4];
    pj_str_t name = pj_str((char *)label);
    unsigned samples_per_frame =
        mc->audio_frame_ptime * mc->clock_rate * mc->channel_count / 1000;
    unsigned i;
    pj_status_t status;

    status = pjmedia_tonegen_create2(g_pool, &name, mc->clock_rate,
                                     mc->channel_count, samples_per_frame, 16,
                                     PJMEDIA_TONEGEN_LOOP, &tone->port);
    if (status != PJ_SUCCESS)
        return status;

    pj_bzero(desc, sizeof(desc));
    for (i = 0; i < count; ++i) {
        desc[i].freq1 = (short)freq1;
        desc[i].freq2 = (short)freq2;
        desc[i].on_msec = (short)on_msec;
        desc[i].off_msec = (short)off_msec;
    }
    desc[count - 1].off_msec = (short)pause_msec;
    pjmedia_tonegen_play(tone->port, count, desc, PJMEDIA_TONEGEN_LOOP);

    return pjsua_conf_add_port(g_pool, tone->port, &tone->slot);
}

static void tone_start(ts_tone *tone)
{
    if (tone->playing || tone->slot == PJSUA_INVALID_ID)
        return;
    tone->playing = PJ_TRUE;
    pjsua_conf_connect(tone->slot, 0);
}

static void tone_stop(ts_tone *tone)
{
    if (!tone->playing)
        return;
    tone->playing = PJ_FALSE;
    pjsua_conf_disconnect(tone->slot, 0);
    pjmedia_tonegen_rewind(tone->port);
}

static void tone_destroy(ts_tone *tone)
{
    tone_stop(tone);
    if (tone->slot != PJSUA_INVALID_ID)
        pjsua_conf_remove_port(tone->slot);
    if (tone->port)
        pjmedia_port_destroy(tone->port);
    tone->port = NULL;
    tone->slot = PJSUA_INVALID_ID;
}

static void ringdev_stop(void)
{
    if (g_ringdev_snd) {
        pjmedia_snd_port_disconnect(g_ringdev_snd);
        pjmedia_snd_port_destroy(g_ringdev_snd);
        g_ringdev_snd = NULL;
    }
    if (g_ringdev_src) {
        pjmedia_port_destroy(g_ringdev_src);
        g_ringdev_src = NULL;
    }
    if (g_ringdev_pool) {
        pj_pool_release(g_ringdev_pool);
        g_ringdev_pool = NULL;
    }
}

/* Rings on the separate device. False if it cannot be opened, in which case
 * the caller rings on the call audio device instead. */
static pj_bool_t ringdev_start(void)
{
    pj_status_t status;

    if (g_ringdev_snd)
        return PJ_TRUE;
    g_ringdev_pool = pjsua_pool_create("ringdev", 4000, 4000);
    if (!g_ringdev_pool)
        return PJ_FALSE;

    if (g_ring_path[0]) {
        status = pjmedia_wav_player_port_create(g_ringdev_pool, g_ring_path, 20,
                                                0, 0, &g_ringdev_src);
    } else {
        status = pjmedia_tonegen_create2(g_ringdev_pool, NULL, 16000, 1, 320, 16,
                                         PJMEDIA_TONEGEN_LOOP, &g_ringdev_src);
        if (status == PJ_SUCCESS) {
            /* Same pattern as g_ring. */
            pjmedia_tone_desc desc[3];
            unsigned i;

            pj_bzero(desc, sizeof(desc));
            for (i = 0; i < 3; ++i) {
                desc[i].freq1 = 800;
                desc[i].freq2 = 640;
                desc[i].on_msec = 200;
                desc[i].off_msec = 100;
            }
            desc[2].off_msec = 3000;
            pjmedia_tonegen_play(g_ringdev_src, 3, desc, PJMEDIA_TONEGEN_LOOP);
        }
    }
    if (status == PJ_SUCCESS)
        status = pjmedia_snd_port_create_player(
            g_ringdev_pool, g_ring_dev, PJMEDIA_PIA_SRATE(&g_ringdev_src->info),
            PJMEDIA_PIA_CCNT(&g_ringdev_src->info),
            PJMEDIA_PIA_SPF(&g_ringdev_src->info), 16, 0, &g_ringdev_snd);
    if (status == PJ_SUCCESS)
        status = pjmedia_snd_port_connect(g_ringdev_snd, g_ringdev_src);
    if (status != PJ_SUCCESS) {
        ringdev_stop();
        return PJ_FALSE;
    }
    return PJ_TRUE;
}

static void ring_start(pj_bool_t in_call)
{
    if (in_call) {
        /* Already talking: a quiet beep in the ear, not a ring in the room. */
        tone_start(&g_waiting);
    } else if (g_ring_dev >= 0 && ringdev_start()) {
        /* Ringing on its own device. */
    } else if (g_ring_player != PJSUA_INVALID_ID) {
        if (!g_ring_player_on) {
            g_ring_player_on = PJ_TRUE;
            pjsua_player_set_pos(g_ring_player, 0);
            pjsua_conf_connect(pjsua_player_get_conf_port(g_ring_player), 0);
        }
    } else {
        tone_start(&g_ring);
    }
}

static void ring_stop(void)
{
    ringdev_stop();
    tone_stop(&g_ring);
    tone_stop(&g_waiting);
    if (g_ring_player_on) {
        g_ring_player_on = PJ_FALSE;
        pjsua_conf_disconnect(pjsua_player_get_conf_port(g_ring_player), 0);
    }
}

static int slot_of(pjsua_acc_id acc_id)
{
    int i;

    if (acc_id == PJSUA_INVALID_ID)
        return -1;
    for (i = 0; i < TS_MAX_ACCOUNTS; ++i) {
        if (g_accs[i] == acc_id)
            return i;
    }
    return -1;
}

static void forget_accounts(void)
{
    int i;

    for (i = 0; i < TS_MAX_ACCOUNTS; ++i)
        g_accs[i] = PJSUA_INVALID_ID;
    g_default = -1;
}

/* The account outgoing requests are sent from. */
static pjsua_acc_id outgoing_acc(void)
{
    if (g_default >= 0 && g_accs[g_default] != PJSUA_INVALID_ID)
        return g_accs[g_default];
    return g_local_acc;
}

static void emit_call(pjsua_call_id call_id, int state, const pjsua_call_info *ci)
{
    ts_event ev;

    if (!g_cb)
        return;
    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_CALL;
    ev.state = state;
    ev.call_id = call_id;
    ev.account = slot_of(ci->acc_id);
    copy_pj_str(ev.remote, sizeof(ev.remote), &ci->remote_info);
    if (state == TS_CALL_ENDED) {
        ev.code = ci->last_status;
        copy_pj_str(ev.reason, sizeof(ev.reason), &ci->last_status_text);
    }
    g_cb(&ev, g_user);
}

/* Connects (or separates) every pair of calls that has audio flowing. */
static void bridge_calls(pj_bool_t connect)
{
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i, j;
    pjsua_call_info a, b;

    if (pjsua_enum_calls(ids, &count) != PJ_SUCCESS)
        return;
    for (i = 0; i < count; ++i) {
        if (pjsua_call_get_info(ids[i], &a) != PJ_SUCCESS ||
            a.media_status != PJSUA_CALL_MEDIA_ACTIVE)
            continue;
        for (j = 0; j < count; ++j) {
            if (j == i || pjsua_call_get_info(ids[j], &b) != PJ_SUCCESS ||
                b.media_status != PJSUA_CALL_MEDIA_ACTIVE)
                continue;
            if (connect)
                pjsua_conf_connect(a.conf_slot, b.conf_slot);
            else
                pjsua_conf_disconnect(a.conf_slot, b.conf_slot);
        }
    }
}

static pj_bool_t has_other_calls(pjsua_call_id call_id)
{
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i;

    if (pjsua_enum_calls(ids, &count) != PJ_SUCCESS)
        return PJ_FALSE;
    for (i = 0; i < count; ++i) {
        if (ids[i] != call_id && pjsua_call_is_active(ids[i]))
            return PJ_TRUE;
    }
    return PJ_FALSE;
}

/* True when a call other than call_id is still ringing here. */
static pj_bool_t unanswered_call(pjsua_call_id call_id)
{
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i;
    pjsua_call_info ci;

    if (pjsua_enum_calls(ids, &count) != PJ_SUCCESS)
        return PJ_FALSE;
    for (i = 0; i < count; ++i) {
        if (ids[i] != call_id && pjsua_call_get_info(ids[i], &ci) == PJ_SUCCESS &&
            ci.role == PJSIP_ROLE_UAS &&
            (ci.state == PJSIP_INV_STATE_INCOMING || ci.state == PJSIP_INV_STATE_EARLY))
            return PJ_TRUE;
    }
    return PJ_FALSE;
}

/* Puts every connected call except call_id on hold. */
static void hold_others(pjsua_call_id call_id)
{
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i;
    pjsua_call_info ci;

    if (pjsua_enum_calls(ids, &count) != PJ_SUCCESS)
        return;
    for (i = 0; i < count; ++i) {
        if (ids[i] != call_id && pjsua_call_get_info(ids[i], &ci) == PJ_SUCCESS &&
            ci.state == PJSIP_INV_STATE_CONFIRMED &&
            ci.media_status == PJSUA_CALL_MEDIA_ACTIVE)
            pjsua_call_set_hold(ids[i], NULL);
    }
    g_conference = PJ_FALSE;
}

static void record_stop(void)
{
    if (g_rec != PJSUA_INVALID_ID) {
        pjsua_recorder_destroy(g_rec);
        g_rec = PJSUA_INVALID_ID;
    }
}

static void on_incoming_call(pjsua_acc_id acc_id, pjsua_call_id call_id,
                             pjsip_rx_data *rdata)
{
    pjsua_call_info ci;

    PJ_UNUSED_ARG(acc_id);
    PJ_UNUSED_ARG(rdata);

    pj_bool_t in_call = has_other_calls(call_id);

    /* One call can wait while another is in progress; a third is busy.
     * (The count includes this call.) */
    if (g_dnd || (g_single_call && pjsua_call_get_count() > 2)) {
        pjsua_call_answer(call_id, PJSIP_SC_BUSY_HERE, NULL, NULL);
        return;
    }
    if (pjsua_call_get_info(call_id, &ci) != PJ_SUCCESS)
        return;

    pjsua_call_answer(call_id, PJSIP_SC_RINGING, NULL, NULL);
    emit_call(call_id, TS_CALL_INCOMING, &ci);
    /* Never auto answer over a call that is already in progress. */
    if (g_auto_answer && !(g_single_call && in_call))
        pjsua_call_answer(call_id, PJSIP_SC_OK, NULL, NULL);
    else
        ring_start(in_call);
}

static void on_call_state(pjsua_call_id call_id, pjsip_event *e)
{
    pjsua_call_info ci;

    PJ_UNUSED_ARG(e);
    if (pjsua_call_get_info(call_id, &ci) != PJ_SUCCESS)
        return;

    switch (ci.state) {
    case PJSIP_INV_STATE_CALLING:
        emit_call(call_id, TS_CALL_CALLING, &ci);
        break;
    case PJSIP_INV_STATE_EARLY:
        /* The incoming leg was already announced by on_incoming_call. */
        if (ci.role == PJSIP_ROLE_UAC) {
            /* Local ringback, unless the server is already sending audio. */
            if (ci.media_status != PJSUA_CALL_MEDIA_ACTIVE)
                tone_start(&g_ringback);
            emit_call(call_id, TS_CALL_RINGING, &ci);
        }
        break;
    case PJSIP_INV_STATE_CONFIRMED:
        tone_stop(&g_ringback);
        ring_stop();
        emit_call(call_id, TS_CALL_ACTIVE, &ci);
        break;
    case PJSIP_INV_STATE_DISCONNECTED:
        tone_stop(&g_ringback);
        ring_stop();
        if (!has_other_calls(call_id)) {
            g_conference = PJ_FALSE;
            record_stop();
        } else if (unanswered_call(call_id)) {
            /* The call that was waiting is now the only one: ring properly. */
            ring_start(PJ_FALSE);
        }
        emit_call(call_id, TS_CALL_ENDED, &ci);
        break;
    default:
        break;
    }
}

static void on_call_media_state(pjsua_call_id call_id)
{
    pjsua_call_info ci;

    if (pjsua_call_get_info(call_id, &ci) != PJ_SUCCESS)
        return;

    if (ci.media_status == PJSUA_CALL_MEDIA_ACTIVE) {
        /* Early media from the server replaces our own ringback. */
        tone_stop(&g_ringback);
        /* Bridge the call with the sound device (conference port 0). */
        pjsua_conf_connect(ci.conf_slot, 0);
        pjsua_conf_connect(0, ci.conf_slot);
        if (g_conference)
            bridge_calls(PJ_TRUE);
        if (g_rec != PJSUA_INVALID_ID)
            pjsua_conf_connect(ci.conf_slot, pjsua_recorder_get_conf_port(g_rec));
        if (ci.state == PJSIP_INV_STATE_CONFIRMED)
            emit_call(call_id, TS_CALL_ACTIVE, &ci);
    } else if (ci.media_status == PJSUA_CALL_MEDIA_LOCAL_HOLD) {
        emit_call(call_id, TS_CALL_HELD, &ci);
    }
}

static void on_call_transfer_status(pjsua_call_id call_id, int st_code,
                                    const pj_str_t *st_text, pj_bool_t final,
                                    pj_bool_t *p_cont)
{
    ts_event ev;
    pj_bool_t ok = st_code / 100 == 2;

    /* 1xx only says the other side is still trying. */
    if (!ok && !final && st_code < 300)
        return;

    *p_cont = PJ_FALSE;
    if (g_cb) {
        pj_bzero(&ev, sizeof(ev));
        ev.kind = TS_EVENT_TRANSFER;
        ev.state = ok;
        ev.call_id = call_id;
        ev.code = st_code;
        copy_pj_str(ev.reason, sizeof(ev.reason), st_text);
        g_cb(&ev, g_user);
    }
    /* The far end is now talking to the transfer target; our leg is done. */
    if (ok)
        pjsua_call_hangup(call_id, 0, NULL, NULL);
}

/* Case-insensitive search for a header line in a message body; returns the
 * text after "name:" with leading spaces skipped, or NULL. */
static const char *body_field(const char *body, const char *name)
{
    pj_size_t len = strlen(name);
    const char *line = body;

    while (line && *line) {
        if (pj_ansi_strnicmp(line, name, len) == 0 && line[len] == ':') {
            line += len + 1;
            while (*line == ' ' || *line == '\t')
                ++line;
            return line;
        }
        line = strchr(line, '\n');
        if (line)
            ++line;
    }
    return NULL;
}

/* Voicemail status (RFC 3842 message-summary). */
static void on_mwi_info(pjsua_acc_id acc_id, pjsua_mwi_info *info)
{
    char body[512];
    const char *value;
    pjsip_msg_body *b;
    ts_event ev;
    int len;

    if (!g_cb || slot_of(acc_id) < 0 || !info->rdata || !info->rdata->msg_info.msg)
        return;
    b = info->rdata->msg_info.msg->body;
    if (!b || !b->data || b->len == 0)
        return;
    len = (int)b->len < (int)sizeof(body) - 1 ? (int)b->len : (int)sizeof(body) - 1;
    pj_memcpy(body, b->data, len);
    body[len] = '\0';

    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_VOICEMAIL;
    ev.account = slot_of(acc_id);
    value = body_field(body, "Messages-Waiting");
    ev.state = value && pj_ansi_strnicmp(value, "yes", 3) == 0;
    /* "Voice-Message: new/old" */
    value = body_field(body, "Voice-Message");
    if (value)
        ev.code = atoi(value);
    g_cb(&ev, g_user);
}

static void on_pager(pjsua_call_id call_id, const pj_str_t *from,
                     const pj_str_t *to, const pj_str_t *contact,
                     const pj_str_t *mime_type, const pj_str_t *body)
{
    ts_event ev;
    pj_str_t plain = pj_str("text/plain");

    PJ_UNUSED_ARG(call_id);
    PJ_UNUSED_ARG(to);
    PJ_UNUSED_ARG(contact);
    /* Typing indicators and other non-text payloads are not messages. */
    if (!g_cb || body->slen <= 0 ||
        (mime_type->slen > 0 && pj_strnicmp(mime_type, &plain, plain.slen) != 0))
        return;

    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_MESSAGE;
    copy_pj_str(ev.remote, sizeof(ev.remote), from);
    copy_pj_str(ev.text, sizeof(ev.text), body);
    g_cb(&ev, g_user);
}

static void on_pager_status(pjsua_call_id call_id, const pj_str_t *to,
                            const pj_str_t *body, void *user_data,
                            pjsip_status_code status, const pj_str_t *reason)
{
    ts_event ev;

    PJ_UNUSED_ARG(call_id);
    PJ_UNUSED_ARG(user_data);
    if (!g_cb || status / 100 == 2)
        return;

    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_MESSAGE_FAILED;
    ev.code = status;
    copy_pj_str(ev.remote, sizeof(ev.remote), to);
    copy_pj_str(ev.reason, sizeof(ev.reason), reason);
    copy_pj_str(ev.text, sizeof(ev.text), body);
    g_cb(&ev, g_user);
}

static void on_buddy_state(pjsua_buddy_id buddy_id)
{
    pjsua_buddy_info info;
    ts_event ev;

    if (!g_cb || pjsua_buddy_get_info(buddy_id, &info) != PJ_SUCCESS)
        return;

    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_PRESENCE;
    ev.state = info.status == PJSUA_BUDDY_STATUS_ONLINE    ? TS_PRESENCE_ONLINE
               : info.status == PJSUA_BUDDY_STATUS_OFFLINE ? TS_PRESENCE_OFFLINE
                                                           : TS_PRESENCE_UNKNOWN;
    copy_pj_str(ev.remote, sizeof(ev.remote), &info.uri);
    copy_pj_str(ev.reason, sizeof(ev.reason), &info.status_text);
    g_cb(&ev, g_user);
}

static void on_reg_state2(pjsua_acc_id acc_id, pjsua_reg_info *info)
{
    pjsua_acc_info ai;
    ts_event ev;

    PJ_UNUSED_ARG(info);
    if (!g_cb || slot_of(acc_id) < 0)
        return;
    if (pjsua_acc_get_info(acc_id, &ai) != PJ_SUCCESS)
        return;

    pj_bzero(&ev, sizeof(ev));
    ev.kind = TS_EVENT_REGISTRATION;
    ev.account = slot_of(acc_id);
    ev.code = ai.status;
    if (ai.status / 100 == 2) {
        ev.state = ai.expires > 0 ? TS_REG_REGISTERED : TS_REG_UNREGISTERED;
    } else {
        ev.state = TS_REG_FAILED;
        copy_pj_str(ev.reason, sizeof(ev.reason), &ai.status_text);
    }
    g_cb(&ev, g_user);
}

int ts_init(int null_audio, int verify_tls, ts_event_cb cb, void *user)
{
    pjsua_config cfg;
    pjsua_logging_config log_cfg;
    pjsua_media_config media_cfg;
    pjsua_transport_config tp_cfg;
    pj_status_t status;

    if (g_running)
        return PJ_EEXISTS;

    status = pjsua_create();
    if (status != PJ_SUCCESS)
        return status;

    g_cb = cb;
    g_user = user;

    /* Keep large requests on UDP. By default pjsip retries anything over
     * 1300 bytes on TCP, which fails for accounts bound to the UDP transport
     * and for the many PBXs that only listen on UDP. */
    pjsip_cfg()->endpt.disable_tcp_switch = PJ_TRUE;

    pjsua_config_default(&cfg);
    cfg.max_calls = 4;
    cfg.user_agent = pj_str("TalkSIP/0.1");
    cfg.cb.on_incoming_call = &on_incoming_call;
    cfg.cb.on_call_state = &on_call_state;
    cfg.cb.on_call_media_state = &on_call_media_state;
    cfg.cb.on_reg_state2 = &on_reg_state2;
    cfg.cb.on_call_transfer_status = &on_call_transfer_status;
    cfg.cb.on_mwi_info = &on_mwi_info;
    cfg.cb.on_buddy_state = &on_buddy_state;
    cfg.cb.on_pager = &on_pager;
    cfg.cb.on_pager_status = &on_pager_status;

    pjsua_logging_config_default(&log_cfg);
    log_cfg.level = 3;
    log_cfg.console_level = 3;

    pjsua_media_config_default(&media_cfg);

    status = pjsua_init(&cfg, &log_cfg, &media_cfg);
    if (status != PJ_SUCCESS)
        goto on_error;

    /* Port 0 lets the OS pick, so Talk SIP can run next to another softphone. */
    pjsua_transport_config_default(&tp_cfg);
    status = pjsua_transport_create(PJSIP_TRANSPORT_UDP, &tp_cfg, &g_udp);
    if (status != PJ_SUCCESS)
        goto on_error;
    pjsua_transport_config_default(&tp_cfg);
    status = pjsua_transport_create(PJSIP_TRANSPORT_TCP, &tp_cfg, NULL);
    if (status != PJ_SUCCESS)
        goto on_error;
    /* TLS is optional: a PJSIP build without an SSL backend has none. With
     * verification on, the certificate must chain to a root the system
     * trusts and name the server we connected to. */
    pjsua_transport_config_default(&tp_cfg);
    tp_cfg.tls_setting.verify_server = verify_tls ? PJ_TRUE : PJ_FALSE;
    g_has_tls = pjsua_transport_create(PJSIP_TRANSPORT_TLS, &tp_cfg, NULL) == PJ_SUCCESS;

    /* Local account: receives direct IP calls and places calls before
     * (or without) registering. */
    status = pjsua_acc_add_local(g_udp, PJ_TRUE, &g_local_acc);
    if (status != PJ_SUCCESS)
        goto on_error;

    if (null_audio) {
        status = pjsua_set_null_snd_dev();
        if (status != PJ_SUCCESS)
            goto on_error;
    }

    /* Ringback: 440+480 Hz, 2 s on, 4 s off. Ring: three short 800+640 Hz
     * bursts every 3 s. */
    g_pool = pjsua_pool_create("talksip", 1000, 1000);
    status = tone_create(&g_ringback, "ringback", &media_cfg, 440, 480, 2000,
                         4000, 1, 4000);
    if (status == PJ_SUCCESS)
        status = tone_create(&g_ring, "ring", &media_cfg, 800, 640, 200, 100, 3,
                             3000);
    if (status == PJ_SUCCESS)
        status = tone_create(&g_waiting, "waiting", &media_cfg, 440, 0, 250, 150,
                             2, 8000);
    if (status != PJ_SUCCESS)
        goto on_error;

    status = pjsua_start();
    if (status != PJ_SUCCESS)
        goto on_error;

    g_running = PJ_TRUE;
    return PJ_SUCCESS;

on_error:
    tone_destroy(&g_ringback);
    tone_destroy(&g_ring);
    tone_destroy(&g_waiting);
    if (g_pool) {
        pj_pool_release(g_pool);
        g_pool = NULL;
    }
    pjsua_destroy();
    g_udp = g_local_acc = PJSUA_INVALID_ID;
    forget_accounts();
    g_ring_dev = -1;
    g_ring_path[0] = '\0';
    g_cb = NULL;
    return status;
}

void ts_shutdown(void)
{
    if (!g_running)
        return;
    ensure_thread();
    g_cb = NULL;
    record_stop();
    ring_stop();
    if (g_ring_player != PJSUA_INVALID_ID) {
        pjsua_player_destroy(g_ring_player);
        g_ring_player = PJSUA_INVALID_ID;
    }
    g_conference = PJ_FALSE;
    g_use_stun = PJ_FALSE;
    tone_destroy(&g_ringback);
    tone_destroy(&g_ring);
    tone_destroy(&g_waiting);
    pj_pool_release(g_pool);
    g_pool = NULL;
    /* Hangs up calls and unregisters accounts before tearing down. */
    pjsua_destroy();
    g_running = PJ_FALSE;
    g_has_tls = PJ_FALSE;
    g_udp = g_local_acc = PJSUA_INVALID_ID;
    forget_accounts();
    g_ring_dev = -1;
    g_ring_path[0] = '\0';
}

int ts_local_port(void)
{
    pjsua_transport_info ti;

    if (!g_running)
        return 0;
    ensure_thread();
    if (pjsua_transport_get_info(g_udp, &ti) != PJ_SUCCESS)
        return 0;
    return ti.local_name.port;
}

int ts_has_tls(void)
{
    return g_running && g_has_tls;
}

int ts_register(int slot, const char *id, const char *reg_uri,
                const char *username, const char *password, int srtp, int ice)
{
    pjsua_acc_config acc;
    pj_status_t status;

    if (!g_running)
        return PJ_EINVALIDOP;
    if (slot < 0 || slot >= TS_MAX_ACCOUNTS)
        return PJ_EINVAL;
    ensure_thread();

    if (g_accs[slot] != PJSUA_INVALID_ID) {
        pjsua_acc_del(g_accs[slot]);
        g_accs[slot] = PJSUA_INVALID_ID;
    }

    /* pjsua_acc_add() copies every string, so the borrowed pointers are fine. */
    pjsua_acc_config_default(&acc);
    acc.id = pj_str((char *)id);
    acc.reg_uri = pj_str((char *)reg_uri);
    acc.cred_count = 1;
    acc.cred_info[0].realm = pj_str("*");
    acc.cred_info[0].scheme = pj_str("digest");
    acc.cred_info[0].username = pj_str((char *)username);
    acc.cred_info[0].data_type = PJSIP_CRED_DATA_PLAIN_PASSWD;
    acc.cred_info[0].data = pj_str((char *)password);
    acc.use_srtp = srtp == TS_SRTP_MANDATORY  ? PJMEDIA_SRTP_MANDATORY
                   : srtp == TS_SRTP_OPTIONAL ? PJMEDIA_SRTP_OPTIONAL
                                              : PJMEDIA_SRTP_DISABLED;
    /* Allow SRTP on any transport; plenty of PBXs run SDES over UDP. */
    acc.srtp_secure_signaling = 0;
    /* Ask the server for voicemail status; harmless if it has none. */
    acc.mwi_enabled = PJ_TRUE;
    /* ICE finds a media path through NAT; the defaults come from pjsua. */
    acc.sip_stun_use = acc.media_stun_use =
        g_use_stun ? PJSUA_STUN_USE_DEFAULT : PJSUA_STUN_USE_DISABLED;
    acc.ice_cfg_use = PJSUA_ICE_CONFIG_USE_CUSTOM;
    acc.ice_cfg.enable_ice = ice ? PJ_TRUE : PJ_FALSE;

    /* The slot is filled before registration starts, so its first event
     * already finds it. Never let pjsua pick this account as its default:
     * the choice stays with ts_set_default(). */
    status = pjsua_acc_add(&acc, PJ_FALSE, &g_accs[slot]);
    if (status != PJ_SUCCESS) {
        g_accs[slot] = PJSUA_INVALID_ID;
        return status;
    }
    if (g_default < 0 || g_accs[g_default] == PJSUA_INVALID_ID)
        g_default = slot;
    pjsua_acc_set_default(outgoing_acc());
    return PJ_SUCCESS;
}

int ts_unregister(int slot)
{
    pj_status_t status = PJ_SUCCESS;
    int i;

    if (!g_running)
        return PJ_EINVALIDOP;
    if (slot < 0 || slot >= TS_MAX_ACCOUNTS)
        return PJ_EINVAL;
    ensure_thread();
    if (g_accs[slot] != PJSUA_INVALID_ID) {
        status = pjsua_acc_del(g_accs[slot]);
        g_accs[slot] = PJSUA_INVALID_ID;
    }
    if (g_default == slot) {
        g_default = -1;
        for (i = 0; i < TS_MAX_ACCOUNTS && g_default < 0; ++i) {
            if (g_accs[i] != PJSUA_INVALID_ID)
                g_default = i;
        }
    }
    pjsua_acc_set_default(outgoing_acc());
    return status;
}

int ts_set_default(int slot)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    if (slot < 0 || slot >= TS_MAX_ACCOUNTS || g_accs[slot] == PJSUA_INVALID_ID)
        return PJ_EINVAL;
    ensure_thread();
    g_default = slot;
    return pjsua_acc_set_default(g_accs[slot]);
}

int ts_make_call(const char *uri, int *call_id)
{
    pj_str_t dst = pj_str((char *)uri);
    pjsua_call_id id = PJSUA_INVALID_ID;
    pj_status_t status;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();

    status = pjsua_verify_sip_url(uri);
    if (status != PJ_SUCCESS)
        return PJSIP_EINVALIDURI;

    /* A second call: park whoever we are talking to. */
    hold_others(PJSUA_INVALID_ID);

    status = pjsua_call_make_call(outgoing_acc(), &dst, NULL, NULL, NULL, &id);
    if (status == PJ_SUCCESS && call_id)
        *call_id = id;
    return status;
}

int ts_answer(int call_id)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    /* Answering a waiting call parks the one in progress. */
    hold_others(call_id);
    return pjsua_call_answer(call_id, PJSIP_SC_OK, NULL, NULL);
}

int ts_hangup(int call_id)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return pjsua_call_hangup(call_id, 0, NULL, NULL);
}

int ts_set_hold(int call_id, int hold)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return hold ? pjsua_call_set_hold(call_id, NULL)
                : pjsua_call_reinvite(call_id, PJSUA_CALL_UNHOLD, NULL);
}

int ts_dtmf(int call_id, const char *digits)
{
    pj_str_t d = pj_str((char *)digits);

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return pjsua_call_dial_dtmf(call_id, &d);
}

int ts_transfer(int call_id, const char *uri)
{
    pj_str_t dst = pj_str((char *)uri);

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    if (pjsua_verify_sip_url(uri) != PJ_SUCCESS)
        return PJSIP_EINVALIDURI;
    return pjsua_call_xfer(call_id, &dst, NULL);
}

int ts_transfer_to_call(int call_id, int dest_call_id)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return pjsua_call_xfer_replaces(call_id, dest_call_id, 0, NULL);
}

int ts_set_conference(int enabled)
{
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i;
    pjsua_call_info ci;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();

    g_conference = enabled != 0;
    if (g_conference && pjsua_enum_calls(ids, &count) == PJ_SUCCESS) {
        /* Resumed calls are bridged when their audio comes back. */
        for (i = 0; i < count; ++i) {
            if (pjsua_call_get_info(ids[i], &ci) == PJ_SUCCESS &&
                ci.media_status == PJSUA_CALL_MEDIA_LOCAL_HOLD)
                pjsua_call_reinvite(ids[i], PJSUA_CALL_UNHOLD, NULL);
        }
    }
    bridge_calls(g_conference);
    return PJ_SUCCESS;
}

int ts_record_start(const char *path)
{
    pj_str_t file = pj_str((char *)path);
    pjsua_call_id ids[PJSUA_MAX_CALLS];
    unsigned count = PJ_ARRAY_SIZE(ids), i;
    pjsua_call_info ci;
    pjsua_conf_port_id port;
    pj_status_t status;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    if (g_rec != PJSUA_INVALID_ID)
        return PJ_EEXISTS;

    status = pjsua_recorder_create(&file, 0, NULL, 0, 0, &g_rec);
    if (status != PJ_SUCCESS) {
        g_rec = PJSUA_INVALID_ID;
        return status;
    }
    port = pjsua_recorder_get_conf_port(g_rec);
    pjsua_conf_connect(0, port);
    if (pjsua_enum_calls(ids, &count) == PJ_SUCCESS) {
        for (i = 0; i < count; ++i) {
            if (pjsua_call_get_info(ids[i], &ci) == PJ_SUCCESS &&
                ci.media_status == PJSUA_CALL_MEDIA_ACTIVE)
                pjsua_conf_connect(ci.conf_slot, port);
        }
    }
    return PJ_SUCCESS;
}

void ts_record_stop(void)
{
    if (!g_running)
        return;
    ensure_thread();
    record_stop();
}

void ts_set_dnd(int enabled)
{
    g_dnd = enabled;
}

void ts_set_auto_answer(int enabled)
{
    g_auto_answer = enabled;
}

void ts_set_single_call(int enabled)
{
    g_single_call = enabled;
}

int ts_send_message(const char *uri, const char *text)
{
    pj_str_t to = pj_str((char *)uri);
    pj_str_t content = pj_str((char *)text);

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    if (pjsua_verify_sip_url(uri) != PJ_SUCCESS)
        return PJSIP_EINVALIDURI;
    return pjsua_im_send(outgoing_acc(), &to, NULL, &content, NULL, NULL);
}

void ts_buddies_clear(void)
{
    pjsua_buddy_id ids[PJSUA_MAX_BUDDIES];
    unsigned count = PJ_ARRAY_SIZE(ids), i;

    if (!g_running)
        return;
    ensure_thread();
    if (pjsua_enum_buddies(ids, &count) != PJ_SUCCESS)
        return;
    for (i = 0; i < count; ++i)
        pjsua_buddy_del(ids[i]);
}

int ts_buddy_add(const char *uri)
{
    pjsua_buddy_config cfg;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    if (pjsua_verify_sip_url(uri) != PJ_SUCCESS)
        return PJSIP_EINVALIDURI;
    pjsua_buddy_config_default(&cfg);
    cfg.uri = pj_str((char *)uri);
    cfg.subscribe = PJ_TRUE;
    return pjsua_buddy_add(&cfg, NULL);
}

int ts_set_ringtone(const char *path)
{
    pj_str_t file = pj_str((char *)path);
    pjsua_player_id player = PJSUA_INVALID_ID;
    pj_status_t status;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();

    /* Open the new file first, so a bad one leaves the current ring alone. */
    if (file.slen > 0) {
        status = pjsua_player_create(&file, 0, &player);
        if (status != PJ_SUCCESS)
            return status;
    }
    ring_stop();
    if (g_ring_player != PJSUA_INVALID_ID)
        pjsua_player_destroy(g_ring_player);
    g_ring_player = player;
    /* The separate ring device opens the file itself. */
    pj_ansi_strxcpy(g_ring_path, file.slen < (pj_ssize_t)sizeof(g_ring_path) ? path : "",
                    sizeof(g_ring_path));
    return PJ_SUCCESS;
}

int ts_set_ring_device(int playback)
{
    pjmedia_aud_dev_info info;

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    if (playback >= 0 && (pjmedia_aud_dev_get_info(playback, &info) != PJ_SUCCESS ||
                          info.output_count == 0))
        return PJ_EINVAL;
    ring_stop();
    g_ring_dev = playback < 0 ? -1 : playback;
    return PJ_SUCCESS;
}

int ts_ring_device_active(void)
{
    return g_ringdev_snd != NULL;
}

int ts_set_stun(const char *server)
{
    pj_str_t srv = pj_str((char *)server);

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    /* pjsua cannot forget a server once set, so "off" is recorded here and
     * applied per account in ts_register(). */
    g_use_stun = srv.slen > 0;
    if (!g_use_stun)
        return PJ_SUCCESS;
    /* Resolved in the background; a server that cannot be reached is
     * ignored rather than blocking calls. */
    return pjsua_update_stun_servers(1, &srv, PJ_FALSE);
}

int ts_codec_count(void)
{
    pjsua_codec_info codecs[32];
    unsigned count = PJ_ARRAY_SIZE(codecs);

    if (!g_running)
        return 0;
    ensure_thread();
    if (pjsua_enum_codecs(codecs, &count) != PJ_SUCCESS)
        return 0;
    return (int)count;
}

int ts_codec_info(int index, char *id, int len, int *priority)
{
    pjsua_codec_info codecs[32];
    unsigned count = PJ_ARRAY_SIZE(codecs);
    pj_status_t status;

    if (!g_running || len <= 0)
        return PJ_EINVALIDOP;
    ensure_thread();
    status = pjsua_enum_codecs(codecs, &count);
    if (status != PJ_SUCCESS)
        return status;
    if (index < 0 || (unsigned)index >= count)
        return PJ_ENOTFOUND;
    copy_pj_str(id, len, &codecs[index].codec_id);
    *priority = codecs[index].priority;
    return PJ_SUCCESS;
}

int ts_codec_set_priority(const char *id, int priority)
{
    pj_str_t codec = pj_str((char *)id);

    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return pjsua_codec_set_priority(&codec, (pj_uint8_t)priority);
}

int ts_audio_device_count(void)
{
    if (!g_running)
        return 0;
    ensure_thread();
    return (int)pjmedia_aud_dev_count();
}

int ts_audio_device_info(int index, char *name, int len, char *driver,
                         int driver_len, int *inputs, int *outputs)
{
    pjmedia_aud_dev_info info;
    pj_status_t status;

    if (!g_running || len <= 0 || driver_len <= 0)
        return PJ_EINVALIDOP;
    ensure_thread();
    status = pjmedia_aud_dev_get_info(index, &info);
    if (status != PJ_SUCCESS)
        return status;
    pj_ansi_strxcpy(name, info.name, len);
    pj_ansi_strxcpy(driver, info.driver, driver_len);
    *inputs = (int)info.input_count;
    *outputs = (int)info.output_count;
    return PJ_SUCCESS;
}

int ts_set_audio_devices(int capture, int playback)
{
    if (!g_running)
        return PJ_EINVALIDOP;
    ensure_thread();
    return pjsua_set_snd_dev(capture < 0 ? PJMEDIA_AUD_DEFAULT_CAPTURE_DEV : capture,
                             playback < 0 ? PJMEDIA_AUD_DEFAULT_PLAYBACK_DEV : playback);
}

void ts_set_levels(float mic, float speaker)
{
    if (!g_running)
        return;
    ensure_thread();
    /* Port 0 is the sound device: "rx" is what the mic sends into the bridge. */
    pjsua_conf_adjust_rx_level(0, mic);
    pjsua_conf_adjust_tx_level(0, speaker);
}

void ts_strerror(int status, char *buf, int len)
{
    if (len <= 0)
        return;
    buf[0] = '\0';
    pj_strerror(status, buf, len);
}
