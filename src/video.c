#include <mpv/client.h>
#include <mpv/render.h>
#include <stdint.h>
#include <arpa/inet.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <signal.h>

typedef struct {
    int size[2];
    size_t stride;
    uint8_t *pixels;
} Surface;

static int resize(mpv_handle *player, Surface *surface) {
    int64_t width, height;
    if (mpv_get_property(player, "dwidth", MPV_FORMAT_INT64, &width) < 0 ||
        mpv_get_property(player, "dheight", MPV_FORMAT_INT64, &height) < 0 ||
        width <= 0 || height <= 0) return 0;
    while (width > 8192 || height > 8192 || width * height > 8192 * 4320) {
        width = width > 1 ? width / 2 : 1;
        height = height > 1 ? height / 2 : 1;
    }
    if (width == surface->size[0] && height == surface->size[1]) return 0;
    size_t stride = ((size_t)width * 4 + 63) & ~(size_t)63;
    uint8_t *pixels = aligned_alloc(64, stride * (size_t)height);
    if (!pixels) return -1;
    free(surface->pixels);
    *surface = (Surface){{(int)width, (int)height}, stride, pixels};
    return 0;
}

static void wakeup(void *context) {
    mpv_wakeup(context);
}

static int frame(mpv_render_context *renderer, Surface *surface) {
    if (!surface->pixels) return 0;
    mpv_render_param target[] = {
        {MPV_RENDER_PARAM_SW_SIZE, surface->size},
        {MPV_RENDER_PARAM_SW_FORMAT, "bgr0"},
        {MPV_RENDER_PARAM_SW_STRIDE, &surface->stride},
        {MPV_RENDER_PARAM_SW_POINTER, surface->pixels},
        {MPV_RENDER_PARAM_INVALID, NULL}
    };
    if (mpv_render_context_render(renderer, target) < 0) return -1;
    uint32_t header[2] = {htonl((uint32_t)surface->size[0]), htonl((uint32_t)surface->size[1])};
    if (fwrite(header, sizeof(header), 1, stdout) != 1) return -1;
    size_t length = (size_t)surface->size[0] * 4;
    for (int y = 0; y < surface->size[1]; y++) {
        uint8_t *row = surface->pixels + (size_t)y * surface->stride;
        for (size_t x = 3; x < length; x += 4) row[x] = 255;
        if (fwrite(row, length, 1, stdout) != 1) return -1;
    }
    return fflush(stdout);
}

int main(int argc, char **argv) {
    if (argc > 2 || (argc == 2 && strcmp(argv[1], "--no-audio") != 0)) return EXIT_FAILURE;
    if (prctl(PR_SET_PDEATHSIG, SIGTERM) != 0) return EXIT_FAILURE;
    mpv_handle *player = mpv_create();
    if (!player) return EXIT_FAILURE;
    mpv_render_context *renderer = NULL;
    int status = EXIT_FAILURE;
    Surface surface = {0};
    if (argc == 2 && mpv_set_option_string(player,"audio","no") < 0) goto done;
    if (mpv_set_option_string(player,"vo","libmpv") < 0 ||
        mpv_set_option_string(player,"idle","yes") < 0 ||
        mpv_set_option_string(player,"ytdl","no") < 0 ||
        mpv_set_option_string(player,"autoload-files","no") < 0 ||
        mpv_set_option_string(player,"network-timeout","45") < 0 ||
        mpv_set_option_string(player,"input-ipc-client","fd://0") < 0 ||
        mpv_initialize(player) < 0) goto done;
    mpv_render_param options[] = {
        {MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_API_TYPE_SW},
        {MPV_RENDER_PARAM_INVALID, NULL}
    };
    if (mpv_render_context_create(&renderer, player, options) < 0) goto done;
    mpv_render_context_set_update_callback(renderer, wakeup, player);
    if (fputs("LF2\n",stdout) < 0 || fflush(stdout) != 0) goto done;
    for (;;) {
        const mpv_event *event = mpv_wait_event(player,-1);
        if (event->event_id == MPV_EVENT_SHUTDOWN) break;
        if (event->event_id == MPV_EVENT_VIDEO_RECONFIG && resize(player, &surface) != 0) goto done;
        if (mpv_render_context_update(renderer) & MPV_RENDER_UPDATE_FRAME) {
            if (!surface.pixels && resize(player, &surface) != 0) goto done;
            if (frame(renderer, &surface) != 0) goto done;
        }
    }
    status = EXIT_SUCCESS;
done:
    free(surface.pixels);
    if (renderer) mpv_render_context_free(renderer);
    mpv_terminate_destroy(player);
    return status;
}
