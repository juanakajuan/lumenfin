#define _POSIX_C_SOURCE 200809L

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <mpv/client.h>
#include <mpv/render.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <unistd.h>

#define SHM_SLOTS 3u
#define SHM_PAGE_SIZE 4096u
#define SHM_SLOT_HEADER_BYTES 64u
#define SHM_SLOT_TRAILER_BYTES 8u

typedef struct {
    int size[2];
    int64_t viewport_width;
    int64_t viewport_height;
    size_t stride;
    size_t frame_bytes;
    size_t trailer_offset;
    size_t slot_bytes;
    size_t map_bytes;
    size_t shm_file_bytes;
    int shm_fd;
    uint8_t *pixels;
    uint32_t seq;
} Surface;

static uint64_t shm_writing_stamp(uint32_t seq) {
    return (uint64_t)seq * 2u + 1u;
}

static uint64_t shm_done_stamp(uint32_t seq) {
    return (uint64_t)seq * 2u + 2u;
}

static size_t shm_trailer_rel_offset(size_t frame_bytes) {
    return (SHM_SLOT_HEADER_BYTES + frame_bytes + 7u) & ~(size_t)7u;
}

static int shm_grow(int fd, size_t bytes) {
    if (bytes == 0 || bytes > (size_t)INT32_MAX) return -1;
    off_t len = (off_t)bytes;
    int err;
    do {
        err = posix_fallocate(fd, 0, len);
    } while (err == EINTR);
    if (err == 0) return 0;
    if (err == EOPNOTSUPP || err == EINVAL) {
        return ftruncate(fd, len) == 0 ? 0 : -1;
    }
    return -1;
}

static void surface_invalidate_slots(Surface *surface) {
    if (surface->shm_fd < 0 || !surface->pixels || surface->pixels == MAP_FAILED) return;
    for (uint32_t s = 0; s < SHM_SLOTS; s++) {
        size_t slot_off = (size_t)s * surface->slot_bytes;
        if (slot_off + sizeof(uint64_t) <= surface->map_bytes) {
            _Atomic uint64_t *pre = (_Atomic uint64_t *)(void *)(surface->pixels + slot_off);
            atomic_store_explicit(pre, 0u, memory_order_release);
        }
    }
    atomic_thread_fence(memory_order_seq_cst);
}

static void surface_release_buffer(Surface *surface) {
    if (!surface->pixels) return;
    if (surface->shm_fd >= 0) {
        if (surface->pixels != MAP_FAILED) {
            munmap(surface->pixels, surface->map_bytes);
        }
    } else {
        free(surface->pixels);
    }
    surface->pixels = NULL;
    surface->map_bytes = 0;
}

static int64_t viewport_dimension(const char *text) {
    if (!text || !*text || text[strspn(text, "0123456789")] != '\0') return 0;
    errno = 0;
    unsigned long value = strtoul(text, NULL, 10);
    return errno == 0 && value <= UINT32_MAX ? (int64_t)value : 0;
}

static bool update_viewport(Surface *surface, const mpv_event_client_message *msg) {
    if (msg->num_args != 3 || strcmp(msg->args[0], "lumenfin-viewport") != 0) return false;
    int64_t width = viewport_dimension(msg->args[1]);
    int64_t height = viewport_dimension(msg->args[2]);
    if (!width || !height ||
        (surface->viewport_width == width && surface->viewport_height == height)) return false;
    surface->viewport_width = width;
    surface->viewport_height = height;
    return true;
}

static int resize(mpv_handle *player, Surface *surface) {
    int64_t width = 0, height = 0;
    if (mpv_get_property(player, "dwidth", MPV_FORMAT_INT64, &width) < 0 ||
        mpv_get_property(player, "dheight", MPV_FORMAT_INT64, &height) < 0 ||
        width <= 0 || height <= 0) {
        return 0;
    }
    while (width > 8192 || height > 8192 || width * height > 8192 * 4320) {
        width = width > 1 ? width / 2 : 1;
        height = height > 1 ? height / 2 : 1;
    }
    int64_t vw = surface->viewport_width, vh = surface->viewport_height;
    if (vw && vh && (width > vw || height > vh)) {
        if (vw * height <= vh * width) {
            height = (height * vw + width / 2) / width;
            if (!height) height = 1;
            width = vw;
        } else {
            width = (width * vh + height / 2) / height;
            if (!width) width = 1;
            height = vh;
        }
    }
    if (width == surface->size[0] && height == surface->size[1] && surface->pixels != NULL) {
        return 0;
    }

    size_t stride = (size_t)width * 4u;
    size_t frame_bytes = stride * (size_t)height;

    if (surface->shm_fd >= 0) {
        size_t trailer_offset = shm_trailer_rel_offset(frame_bytes);
        size_t slot_used = trailer_offset + SHM_SLOT_TRAILER_BYTES;
        size_t slot_bytes = (slot_used + (size_t)(SHM_PAGE_SIZE - 1u)) & ~(size_t)(SHM_PAGE_SIZE - 1u);
        size_t map_bytes = slot_bytes * (size_t)SHM_SLOTS;
        surface_invalidate_slots(surface);
        surface_release_buffer(surface);
        if (map_bytes > surface->shm_file_bytes) {
            if (shm_grow(surface->shm_fd, map_bytes) != 0) return -1;
            surface->shm_file_bytes = map_bytes;
        }
        void *mapped = mmap(NULL, map_bytes, PROT_READ | PROT_WRITE, MAP_SHARED, surface->shm_fd, 0);
        if (mapped == MAP_FAILED) return -1;
        surface->size[0] = (int)width;
        surface->size[1] = (int)height;
        surface->stride = stride;
        surface->frame_bytes = frame_bytes;
        surface->trailer_offset = trailer_offset;
        surface->slot_bytes = slot_bytes;
        surface->map_bytes = map_bytes;
        surface->pixels = (uint8_t *)mapped;
    } else {
        size_t alloc_bytes = (frame_bytes + 63u) & ~(size_t)63u;
        uint8_t *pixels = aligned_alloc(64, alloc_bytes);
        if (!pixels) return -1;
        surface_release_buffer(surface);
        surface->size[0] = (int)width;
        surface->size[1] = (int)height;
        surface->stride = stride;
        surface->frame_bytes = frame_bytes;
        surface->trailer_offset = 0;
        surface->slot_bytes = frame_bytes;
        surface->map_bytes = alloc_bytes;
        surface->pixels = pixels;
    }
    return 0;
}

static void wakeup(void *context) {
    mpv_wakeup(context);
}

static void set_opaque_alpha(uint8_t *pixels, size_t pixel_count) {
#if defined(__BYTE_ORDER__) && defined(__ORDER_LITTLE_ENDIAN__) && \
    __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
    uint32_t *pixels32 = (uint32_t *)(void *)pixels;
    for (size_t i = 0; i < pixel_count; i++) {
        pixels32[i] |= 0xFF000000u;
    }
#else
    for (size_t i = 0; i < pixel_count; i++) {
        pixels[i * 4u + 3u] = 255u;
    }
#endif
}

static int frame(mpv_render_context *renderer, Surface *surface) {
    if (!surface->pixels) return 0;

    uint32_t slot = 0;
    uint64_t offset = 0;
    uint32_t seq = surface->seq;
    uint8_t *dst = surface->pixels;
    _Atomic uint64_t *pre_stamp = NULL;
    _Atomic uint64_t *post_stamp = NULL;
    if (surface->shm_fd >= 0) {
        slot = seq % SHM_SLOTS;
        offset = (uint64_t)slot * (uint64_t)surface->slot_bytes;
        uint8_t *slot_base = surface->pixels + (size_t)offset;
        dst = slot_base + SHM_SLOT_HEADER_BYTES;
        pre_stamp = (_Atomic uint64_t *)(void *)slot_base;
        post_stamp = (_Atomic uint64_t *)(void *)(slot_base + surface->trailer_offset);
        atomic_store_explicit(pre_stamp, shm_writing_stamp(seq), memory_order_release);
        atomic_thread_fence(memory_order_seq_cst);
    }

    mpv_render_param target[] = {
        {MPV_RENDER_PARAM_SW_SIZE, surface->size},
        {MPV_RENDER_PARAM_SW_FORMAT, "bgr0"},
        {MPV_RENDER_PARAM_SW_STRIDE, &surface->stride},
        {MPV_RENDER_PARAM_SW_POINTER, dst},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    if (mpv_render_context_render(renderer, target) < 0) return -1;

    size_t pixel_count = (size_t)surface->size[0] * (size_t)surface->size[1];
    set_opaque_alpha(dst, pixel_count);

    if (surface->shm_fd >= 0) {
        uint64_t committed = shm_done_stamp(seq);
        atomic_thread_fence(memory_order_release);
        atomic_store_explicit(post_stamp, committed, memory_order_release);
        atomic_store_explicit(pre_stamp, committed, memory_order_release);
        uint32_t desc[6] = {
            htonl(slot),
            htonl((uint32_t)surface->size[0]),
            htonl((uint32_t)surface->size[1]),
            htonl((uint32_t)(offset & 0xFFFFFFFFu)),
            htonl((uint32_t)(offset >> 32)),
            htonl(seq),
        };
        surface->seq++;
        if (fwrite(desc, sizeof(desc), 1, stdout) != 1) return -1;
        return fflush(stdout) == 0 ? 0 : -1;
    }

    uint32_t header[2] = {
        htonl((uint32_t)surface->size[0]),
        htonl((uint32_t)surface->size[1]),
    };
    if (fwrite(header, sizeof(header), 1, stdout) != 1) return -1;
    if (fwrite(dst, surface->frame_bytes, 1, stdout) != 1) return -1;
    return fflush(stdout) == 0 ? 0 : -1;
}

int main(int argc, char **argv) {
    (void)signal(SIGPIPE, SIG_IGN);

    bool no_audio = false;
    const char *shm_path = NULL;
    const char *hwdec_mode = "auto-copy-safe";
    const char *config_file = NULL;

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--no-audio") == 0) {
            no_audio = true;
        } else if (strcmp(argv[i], "--shm") == 0) {
            if (i + 1 >= argc || argv[i + 1][0] == '\0') return EXIT_FAILURE;
            shm_path = argv[++i];
        } else if (strcmp(argv[i], "--hwdec") == 0) {
            if (i + 1 >= argc || argv[i + 1][0] == '\0') return EXIT_FAILURE;
            hwdec_mode = argv[++i];
        } else if (strcmp(argv[i], "--config-file") == 0) {
            if (i + 1 >= argc || argv[i + 1][0] != '/') return EXIT_FAILURE;
            config_file = argv[++i];
        } else {
            return EXIT_FAILURE;
        }
    }

    if (prctl(PR_SET_PDEATHSIG, SIGTERM) != 0) return EXIT_FAILURE;

    Surface surface = {0};
    surface.shm_fd = -1;
    if (shm_path != NULL) {
        surface.shm_fd = open(shm_path, O_RDWR | O_CREAT, 0600);
        if (surface.shm_fd < 0) return EXIT_FAILURE;
    }

    mpv_handle *player = mpv_create();
    if (!player) {
        if (surface.shm_fd >= 0) close(surface.shm_fd);
        return EXIT_FAILURE;
    }

    mpv_render_context *renderer = NULL;
    int status = EXIT_FAILURE;

    (void)mpv_set_option_string(player, "hwdec", hwdec_mode);
    (void)mpv_set_option_string(player, "vd-lavc-threads", "0");
    (void)mpv_set_option_string(player, "sws-fast", "yes");
    (void)mpv_set_option_string(player, "sws-scaler", "fast-bilinear");
    (void)mpv_set_option_string(player, "framedrop", "vo");
    (void)mpv_set_option_string(player, "video-sync", "audio");
    (void)mpv_set_option_string(player, "network-timeout", "45");

    if (config_file != NULL) {
        (void)mpv_load_config_file(player, config_file);
    }

    if (no_audio && mpv_set_option_string(player, "audio", "no") < 0) goto done;

    if (mpv_set_option_string(player, "vo", "libmpv") < 0 ||
        mpv_set_option_string(player, "idle", "yes") < 0 ||
        mpv_set_option_string(player, "ytdl", "no") < 0 ||
        mpv_set_option_string(player, "autoload-files", "no") < 0 ||
        mpv_set_option_string(player, "terminal", "no") < 0 ||
        mpv_set_option_string(player, "config", "no") < 0 ||
        mpv_set_option_string(player, "load-scripts", "no") < 0 ||
        mpv_set_option_string(player, "input-ipc-client", "fd://0") < 0 ||
        mpv_initialize(player) < 0) {
        goto done;
    }

    mpv_render_param options[] = {
        {MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_API_TYPE_SW},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    if (mpv_render_context_create(&renderer, player, options) < 0) goto done;
    mpv_render_context_set_update_callback(renderer, wakeup, player);

    const char *magic = surface.shm_fd >= 0 ? "LF3\n" : "LF2\n";
    if (fputs(magic, stdout) < 0 || fflush(stdout) != 0) goto done;

    bool resize_pending = true;
    for (;;) {
        const mpv_event *event = mpv_wait_event(player, -1);
        if (event->event_id == MPV_EVENT_SHUTDOWN) break;
        if (event->event_id == MPV_EVENT_VIDEO_RECONFIG ||
            (event->event_id == MPV_EVENT_CLIENT_MESSAGE && update_viewport(&surface, event->data))) {
            resize_pending = true;
        }
        if (mpv_render_context_update(renderer) & MPV_RENDER_UPDATE_FRAME) {
            if (resize_pending && resize(player, &surface) != 0) goto done;
            resize_pending = !surface.pixels;
            if (frame(renderer, &surface) != 0) goto done;
        }
    }
    status = EXIT_SUCCESS;

done:
    surface_release_buffer(&surface);
    if (surface.shm_fd >= 0) close(surface.shm_fd);
    if (renderer) mpv_render_context_free(renderer);
    mpv_terminate_destroy(player);
    return status;
}
