#define _POSIX_C_SOURCE 200809L

#include <arpa/inet.h>
#include <fcntl.h>
#include <mpv/client.h>
#include <mpv/render.h>
#include <signal.h>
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

typedef struct {
    int size[2];
    size_t stride;
    size_t frame_bytes;
    size_t slot_bytes;
    size_t map_bytes;
    size_t shm_file_bytes;
    int shm_fd;
    uint8_t *pixels;
    uint32_t seq;
} Surface;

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
    if (width == surface->size[0] && height == surface->size[1] && surface->pixels != NULL) {
        return 0;
    }

    size_t stride = (size_t)width * 4u;
    size_t frame_bytes = stride * (size_t)height;

    if (surface->shm_fd >= 0) {
        size_t slot_bytes = (frame_bytes + (size_t)(SHM_PAGE_SIZE - 1u)) & ~(size_t)(SHM_PAGE_SIZE - 1u);
        size_t map_bytes = slot_bytes * (size_t)SHM_SLOTS;
        surface_release_buffer(surface);
        if (map_bytes > surface->shm_file_bytes) {
            if (ftruncate(surface->shm_fd, (off_t)map_bytes) != 0) return -1;
            surface->shm_file_bytes = map_bytes;
        }
        void *mapped = mmap(NULL, map_bytes, PROT_READ | PROT_WRITE, MAP_SHARED, surface->shm_fd, 0);
        if (mapped == MAP_FAILED) return -1;
        surface->size[0] = (int)width;
        surface->size[1] = (int)height;
        surface->stride = stride;
        surface->frame_bytes = frame_bytes;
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
    uint8_t *dst = surface->pixels;
    if (surface->shm_fd >= 0) {
        slot = surface->seq % SHM_SLOTS;
        offset = (uint64_t)slot * (uint64_t)surface->slot_bytes;
        dst = surface->pixels + (size_t)offset;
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
        uint32_t desc[6] = {
            htonl(slot),
            htonl((uint32_t)surface->size[0]),
            htonl((uint32_t)surface->size[1]),
            htonl((uint32_t)(offset & 0xFFFFFFFFu)),
            htonl((uint32_t)(offset >> 32)),
            htonl(surface->seq),
        };
        surface->seq++;
        if (fwrite(desc, sizeof(desc), 1, stdout) != 1) return -1;
        return fflush(stdout);
    }

    uint32_t header[2] = {
        htonl((uint32_t)surface->size[0]),
        htonl((uint32_t)surface->size[1]),
    };
    if (fwrite(header, sizeof(header), 1, stdout) != 1) return -1;
    if (fwrite(dst, surface->frame_bytes, 1, stdout) != 1) return -1;
    return fflush(stdout);
}

int main(int argc, char **argv) {
    bool no_audio = false;
    const char *shm_path = NULL;
    const char *hwdec_mode = "auto-copy-safe";

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--no-audio") == 0) {
            no_audio = true;
        } else if (strcmp(argv[i], "--shm") == 0) {
            if (i + 1 >= argc || argv[i + 1][0] == '\0') return EXIT_FAILURE;
            shm_path = argv[++i];
        } else if (strcmp(argv[i], "--hwdec") == 0) {
            if (i + 1 >= argc || argv[i + 1][0] == '\0') return EXIT_FAILURE;
            hwdec_mode = argv[++i];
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

    if (no_audio && mpv_set_option_string(player, "audio", "no") < 0) goto done;

    (void)mpv_set_option_string(player, "hwdec", hwdec_mode);
    (void)mpv_set_option_string(player, "vd-lavc-threads", "0");
    (void)mpv_set_option_string(player, "sws-fast", "yes");
    (void)mpv_set_option_string(player, "sws-scaler", "fast-bilinear");
    (void)mpv_set_option_string(player, "framedrop", "vo");
    (void)mpv_set_option_string(player, "video-sync", "audio");

    if (mpv_set_option_string(player, "vo", "libmpv") < 0 ||
        mpv_set_option_string(player, "idle", "yes") < 0 ||
        mpv_set_option_string(player, "ytdl", "no") < 0 ||
        mpv_set_option_string(player, "autoload-files", "no") < 0 ||
        mpv_set_option_string(player, "network-timeout", "45") < 0 ||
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

    for (;;) {
        const mpv_event *event = mpv_wait_event(player, -1);
        if (event->event_id == MPV_EVENT_SHUTDOWN) break;
        if (event->event_id == MPV_EVENT_VIDEO_RECONFIG && resize(player, &surface) != 0) goto done;
        if (mpv_render_context_update(renderer) & MPV_RENDER_UPDATE_FRAME) {
            if (!surface.pixels && resize(player, &surface) != 0) goto done;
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
