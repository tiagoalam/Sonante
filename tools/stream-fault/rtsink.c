/* A virtual ALSA output for tests: it consumes at the pace of the clock and reports its fill
 * level like a sound card, so the engine behaves as with a DAC (it plays silence when it has
 * no data in time). Everything written to it goes to a file. No device is ever opened. */
#include <alsa/asoundlib.h>
#include <alsa/pcm_external.h>
#include <errno.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/timerfd.h>
#include <time.h>
#include <unistd.h>

typedef struct {
    snd_pcm_ioplug_t io;
    int timer, running;
    FILE *out;
    struct timespec started;
    unsigned long long written, played, base;
} sink_t;

static unsigned long long position(sink_t *s) {
    struct timespec now;
    if (!s->running) return s->played;
    clock_gettime(CLOCK_MONOTONIC, &now);
    double seconds = (now.tv_sec - s->started.tv_sec) + (now.tv_nsec - s->started.tv_nsec) / 1e9;
    return s->base + (unsigned long long)(seconds * s->io.rate);
}

static void tick(sink_t *s, int on) {
    struct itimerspec spec = {0};
    if (on) spec.it_interval.tv_nsec = spec.it_value.tv_nsec = 5000000;
    timerfd_settime(s->timer, 0, &spec, NULL);
}

static int sink_start(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    clock_gettime(CLOCK_MONOTONIC, &s->started);
    s->base = s->played;
    s->running = 1;
    return 0;
}

static int sink_stop(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    s->played = position(s);
    if (s->played > s->written) s->played = s->written;
    s->running = 0;
    fflush(s->out);
    /* A drop discards what is still queued: a sound card never plays it, so it leaves the file.
     * A drain waits for the queue first and discards nothing. */
    if (s->written > s->played) {
        struct stat st;
        off_t lost = (off_t)(s->written - s->played) * 8; /* S32_LE stereo */
        if (!fstat(fileno(s->out), &st) && st.st_size >= lost && ftruncate(fileno(s->out), st.st_size - lost))
            return -errno;
        s->written = s->played;
    }
    return 0;
}

/* Waits out what is queued, even when asked not to block: under a second, and the engine
 * would otherwise wait for a wake-up this sink does not give while draining. */
static int sink_drain(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    if (!s->running) sink_start(io);
    while (position(s) < s->written) usleep(5000);
    return sink_stop(io);
}

static int sink_prepare(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    s->running = 0;
    s->written = s->played = 0;
    tick(s, 1);
    return 0;
}

static snd_pcm_sframes_t sink_pointer(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    unsigned long long at = position(s);
    if (at > s->written) {
        if (s->running && io->state == SND_PCM_STATE_RUNNING) return -EPIPE; /* underrun */
        at = s->written;
    }
    s->played = at;
    return at % io->buffer_size;
}

static snd_pcm_sframes_t sink_transfer(snd_pcm_ioplug_t *io, const snd_pcm_channel_area_t *areas,
                                       snd_pcm_uframes_t offset, snd_pcm_uframes_t size) {
    sink_t *s = io->private_data;
    const char *data = (const char *)areas->addr + (areas->first + areas->step * offset) / 8;
    fwrite(data, areas->step / 8, size, s->out);
    s->written += size;
    return size;
}

static int sink_poll_revents(snd_pcm_ioplug_t *io, struct pollfd *fds, unsigned int count, unsigned short *revents) {
    sink_t *s = io->private_data;
    unsigned long long expired;
    if (read(s->timer, &expired, sizeof expired) < 0) expired = 0;
    unsigned long long at = position(s);
    unsigned long long queued = s->written > at ? s->written - at : 0;
    *revents = queued + io->period_size <= io->buffer_size ? POLLOUT : 0;
    return 0;
}

static int sink_close(snd_pcm_ioplug_t *io) {
    sink_t *s = io->private_data;
    fclose(s->out);
    close(s->timer);
    free(s);
    return 0;
}

static const snd_pcm_ioplug_callback_t callbacks = {
    .start = sink_start, .stop = sink_stop, .pointer = sink_pointer, .transfer = sink_transfer,
    .prepare = sink_prepare, .drain = sink_drain, .close = sink_close, .poll_revents = sink_poll_revents,
};

SND_PCM_PLUGIN_DEFINE_FUNC(rtsink) {
    snd_config_iterator_t i, next;
    const char *file = NULL;
    snd_config_for_each(i, next, conf) {
        snd_config_t *n = snd_config_iterator_entry(i);
        const char *id;
        if (snd_config_get_id(n, &id) < 0) continue;
        if (!strcmp(id, "file")) snd_config_get_string(n, &file);
    }
    if (!file || stream != SND_PCM_STREAM_PLAYBACK) return -EINVAL;
    sink_t *s = calloc(1, sizeof *s);
    s->out = fopen(file, "ab");
    s->timer = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
    if (!s->out || s->timer < 0) return -EIO;
    s->io.version = SND_PCM_IOPLUG_VERSION;
    s->io.name = "clock-paced test sink";
    s->io.callback = &callbacks;
    s->io.private_data = s;
    s->io.poll_fd = s->timer;
    s->io.poll_events = POLLIN;
    int error = snd_pcm_ioplug_create(&s->io, name, stream, mode);
    if (error < 0) return error;
    static const unsigned int access[] = { SND_PCM_ACCESS_RW_INTERLEAVED };
    static const unsigned int format[] = { SND_PCM_FORMAT_S32_LE };
    snd_pcm_ioplug_set_param_list(&s->io, SND_PCM_IOPLUG_HW_ACCESS, 1, access);
    snd_pcm_ioplug_set_param_list(&s->io, SND_PCM_IOPLUG_HW_FORMAT, 1, format);
    snd_pcm_ioplug_set_param_minmax(&s->io, SND_PCM_IOPLUG_HW_CHANNELS, 2, 2);
    snd_pcm_ioplug_set_param_minmax(&s->io, SND_PCM_IOPLUG_HW_RATE, 44100, 192000);
    snd_pcm_ioplug_set_param_minmax(&s->io, SND_PCM_IOPLUG_HW_PERIOD_BYTES, 4096, 1 << 17);
    snd_pcm_ioplug_set_param_minmax(&s->io, SND_PCM_IOPLUG_HW_BUFFER_BYTES, 8192, 1 << 19);
    snd_pcm_ioplug_set_param_minmax(&s->io, SND_PCM_IOPLUG_HW_PERIODS, 2, 16);
    *pcmp = s->io.pcm;
    return 0;
}
SND_PCM_PLUGIN_SYMBOL(rtsink);
