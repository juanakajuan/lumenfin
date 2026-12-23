#define _POSIX_C_SOURCE 200809L

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <locale.h>
#include <math.h>
#include <mpv/client.h>
#include <mpv/render.h>
#include <mpv/render_gl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wayland-client.h>
#include <wayland-egl.h>

typedef struct {
    int32_t x;
    int32_t y;
    uint32_t logical_width;
    uint32_t logical_height;
    uint32_t physical_width;
    uint32_t physical_height;
    int32_t buffer_scale;
    bool above;
} LumenfinWaylandGeometry;

typedef struct {
    uint64_t presented_frames;
    double presented_fps;
    double frame_ms_avg;
    double frame_ms_max;
    uint64_t late_frames_recent;
    uint64_t late_frames_total;
    bool first_frame_ready;
} LumenfinWaylandTelemetry;

typedef void (*LumenfinFirstFrameCallback)(void *user_data, bool invoke);

typedef struct {
    void *wl_display;
    void *wl_surface;
    LumenfinWaylandGeometry geometry;
    int ipc_fd;
    const char *hwdec_mode;
    const char *config_file;
    bool no_audio;
    LumenfinFirstFrameCallback on_first_frame;
    void *on_first_frame_data;
} LumenfinWaylandConfig;

struct wp_viewporter;
struct wp_viewport;

static const struct wl_interface *viewporter_destroy_types[] = {NULL};
static const struct wl_interface *viewport_types[] = {NULL, NULL, NULL, NULL};

static const struct wl_interface lumenfin_wp_viewport_interface;

static const struct wl_interface *viewporter_get_viewport_types[] = {
    &lumenfin_wp_viewport_interface,
    &wl_surface_interface,
};

static const struct wl_message lumenfin_wp_viewporter_requests[] = {
    {"destroy", "", viewporter_destroy_types},
    {"get_viewport", "no", viewporter_get_viewport_types},
};

static const struct wl_interface lumenfin_wp_viewporter_interface = {
    "wp_viewporter",
    1,
    2,
    lumenfin_wp_viewporter_requests,
    0,
    NULL,
};

static const struct wl_message lumenfin_wp_viewport_requests[] = {
    {"destroy", "", viewporter_destroy_types},
    {"set_source", "ffff", viewport_types},
    {"set_destination", "ii", viewport_types},
};

static const struct wl_interface lumenfin_wp_viewport_interface = {
    "wp_viewport",
    1,
    3,
    lumenfin_wp_viewport_requests,
    0,
    NULL,
};

enum {
    WP_VIEWPORTER_DESTROY_OP = 0,
    WP_VIEWPORTER_GET_VIEWPORT_OP = 1,
    WP_VIEWPORT_DESTROY_OP = 0,
    WP_VIEWPORT_SET_DESTINATION_OP = 2,
};

static struct wp_viewport *lumenfin_wp_viewporter_get_viewport(
    struct wp_viewporter *viewporter,
    struct wl_surface *surface
) {
    struct wl_proxy *id = wl_proxy_marshal_flags(
        (struct wl_proxy *)viewporter,
        WP_VIEWPORTER_GET_VIEWPORT_OP,
        &lumenfin_wp_viewport_interface,
        wl_proxy_get_version((struct wl_proxy *)viewporter),
        0,
        NULL,
        surface
    );
    return (struct wp_viewport *)id;
}

static void lumenfin_wp_viewporter_destroy(struct wp_viewporter *viewporter) {
    wl_proxy_marshal_flags(
        (struct wl_proxy *)viewporter,
        WP_VIEWPORTER_DESTROY_OP,
        NULL,
        wl_proxy_get_version((struct wl_proxy *)viewporter),
        WL_MARSHAL_FLAG_DESTROY
    );
}

static void lumenfin_wp_viewport_set_destination(
    struct wp_viewport *viewport,
    int32_t width,
    int32_t height
) {
    wl_proxy_marshal_flags(
        (struct wl_proxy *)viewport,
        WP_VIEWPORT_SET_DESTINATION_OP,
        NULL,
        wl_proxy_get_version((struct wl_proxy *)viewport),
        0,
        width,
        height
    );
}

static void lumenfin_wp_viewport_destroy(struct wp_viewport *viewport) {
    wl_proxy_marshal_flags(
        (struct wl_proxy *)viewport,
        WP_VIEWPORT_DESTROY_OP,
        NULL,
        wl_proxy_get_version((struct wl_proxy *)viewport),
        WL_MARSHAL_FLAG_DESTROY
    );
}

#define TELEMETRY_RING_CAP 512u
#define GAP_RESET_NS UINT64_C(500000000)
#define WINDOW_NS UINT64_C(1000000000)

typedef struct {
    uint64_t ts_ns;
    uint64_t late_total;
} TelemetrySample;

typedef struct LumenfinWaylandPlayer {
    struct wl_display *parent_display;
    struct wl_surface *parent_surface;
    struct wl_event_queue *queue;
    struct wl_display *wrapped_display;
    struct wl_registry *registry;
    struct wl_compositor *compositor;
    struct wl_subcompositor *subcompositor;
    struct wp_viewporter *viewporter;
    struct wl_surface *video_surface;
    struct wl_subsurface *subsurface;
    struct wp_viewport *viewport;
    struct wl_egl_window *egl_window;

    EGLDisplay egl_display;
    EGLContext egl_context;
    EGLSurface egl_surface;

    mpv_handle *mpv;
    mpv_render_context *render_ctx;

    int ipc_fd;
    char *hwdec_mode;
    char *config_file;
    bool no_audio;

    LumenfinFirstFrameCallback on_first_frame;
    void *on_first_frame_data;

    pthread_t thread;
    bool thread_started;

    pthread_mutex_t lock;
    pthread_cond_t start_cv;
    bool start_done;
    bool start_ok;

    LumenfinWaylandGeometry geometry;
    LumenfinWaylandGeometry pending_geometry;
    bool geometry_dirty;

    double target_fps;
    bool reset_gap_requested;
    atomic_bool stop_requested;

    TelemetrySample ring[TELEMETRY_RING_CAP];
    size_t ring_head;
    size_t ring_len;
    LumenfinWaylandTelemetry telemetry;
} LumenfinWaylandPlayer;

static uint64_t monotonic_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
}

static uint32_t clamp_dim(uint32_t value) {
    if (value == 0) return 1u;
    if (value > 16384u) return 16384u;
    return value;
}

static int32_t clamp_scale(int32_t scale) {
    if (scale < 1) return 1;
    if (scale > 16) return 16;
    return scale;
}

static LumenfinWaylandGeometry sanitize_geometry(LumenfinWaylandGeometry g) {
    g.logical_width = clamp_dim(g.logical_width);
    g.logical_height = clamp_dim(g.logical_height);
    g.physical_width = clamp_dim(g.physical_width);
    g.physical_height = clamp_dim(g.physical_height);
    g.buffer_scale = clamp_scale(g.buffer_scale);
    return g;
}

static void registry_global(
    void *data,
    struct wl_registry *registry,
    uint32_t name,
    const char *interface_name,
    uint32_t version
) {
    LumenfinWaylandPlayer *p = (LumenfinWaylandPlayer *)data;
    if (strcmp(interface_name, wl_compositor_interface.name) == 0) {
        uint32_t bound_ver = version < 4u ? version : 4u;
        p->compositor = (struct wl_compositor *)wl_registry_bind(
            registry,
            name,
            &wl_compositor_interface,
            bound_ver
        );
    } else if (strcmp(interface_name, wl_subcompositor_interface.name) == 0) {
        p->subcompositor = (struct wl_subcompositor *)wl_registry_bind(
            registry,
            name,
            &wl_subcompositor_interface,
            1u
        );
    } else if (strcmp(interface_name, lumenfin_wp_viewporter_interface.name) == 0) {
        p->viewporter = (struct wp_viewporter *)wl_registry_bind(
            registry,
            name,
            &lumenfin_wp_viewporter_interface,
            1u
        );
    }
}

static void registry_global_remove(
    void *data,
    struct wl_registry *registry,
    uint32_t name
) {
    (void)data;
    (void)registry;
    (void)name;
}

static const struct wl_registry_listener registry_listener = {
    registry_global,
    registry_global_remove,
};

static void *mpv_get_proc_addr(void *ctx, const char *name) {
    (void)ctx;
    return (void *)eglGetProcAddress(name);
}

static void mpv_wakeup_cb(void *ctx) {
    mpv_wakeup((mpv_handle *)ctx);
}

static void apply_wayland_surface_geometry(
    LumenfinWaylandPlayer *p,
    LumenfinWaylandGeometry geom,
    bool commit_surface
) {
    if (geom.above) {
        wl_subsurface_place_above(p->subsurface, p->parent_surface);
    } else {
        wl_subsurface_place_below(p->subsurface, p->parent_surface);
    }
    wl_subsurface_set_position(p->subsurface, geom.x, geom.y);
    if (p->viewport != NULL) {
        lumenfin_wp_viewport_set_destination(
            p->viewport,
            (int32_t)geom.logical_width,
            (int32_t)geom.logical_height
        );
    } else {
        wl_surface_set_buffer_scale(p->video_surface, geom.buffer_scale);
    }

    struct wl_region *opaque = wl_compositor_create_region(p->compositor);
    if (opaque != NULL) {
        wl_region_add(
            opaque,
            0,
            0,
            (int32_t)geom.logical_width,
            (int32_t)geom.logical_height
        );
        wl_surface_set_opaque_region(p->video_surface, opaque);
        wl_region_destroy(opaque);
    }

    if (p->egl_window != NULL) {
        wl_egl_window_resize(
            p->egl_window,
            (int)geom.physical_width,
            (int)geom.physical_height,
            0,
            0
        );
    }
    if (commit_surface) {
        wl_surface_commit(p->video_surface);
        wl_surface_commit(p->parent_surface);
    }
    wl_display_flush(p->parent_display);
}

static EGLDisplay get_wayland_egl_display(struct wl_display *dpy) {
    typedef EGLDisplay (*EglGetPlatformDisplayFn)(EGLenum, void *, const EGLAttrib *);
    EglGetPlatformDisplayFn get_plat =
        (EglGetPlatformDisplayFn)eglGetProcAddress("eglGetPlatformDisplay");
    if (get_plat != NULL) {
        EGLDisplay edpy = get_plat(EGL_PLATFORM_WAYLAND_KHR, dpy, NULL);
        if (edpy != EGL_NO_DISPLAY) return edpy;
    }
    PFNEGLGETPLATFORMDISPLAYEXTPROC get_plat_ext =
        (PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress("eglGetPlatformDisplayEXT");
    if (get_plat_ext != NULL) {
        EGLDisplay edpy = get_plat_ext(EGL_PLATFORM_WAYLAND_KHR, dpy, NULL);
        if (edpy != EGL_NO_DISPLAY) return edpy;
    }
    return eglGetDisplay((EGLNativeDisplayType)dpy);
}

static void compute_window_telemetry_locked(LumenfinWaylandPlayer *p, uint64_t now_ns) {
    while (p->ring_len > 1u) {
        uint64_t oldest_ns = p->ring[p->ring_head].ts_ns;
        if (now_ns > oldest_ns && (now_ns - oldest_ns) > WINDOW_NS) {
            p->ring_head = (p->ring_head + 1u) % TELEMETRY_RING_CAP;
            p->ring_len -= 1u;
        } else {
            break;
        }
    }

    if (p->ring_len >= 2u) {
        TelemetrySample oldest = p->ring[p->ring_head];
        size_t last_idx = (p->ring_head + p->ring_len - 1u) % TELEMETRY_RING_CAP;
        uint64_t newest_ns = p->ring[last_idx].ts_ns;
        uint64_t span_ns = newest_ns > oldest.ts_ns ? newest_ns - oldest.ts_ns : 0u;
        if (span_ns > 0u) {
            double seconds = (double)span_ns / 1e9;
            p->telemetry.presented_fps = (double)(p->ring_len - 1u) / seconds;
            p->telemetry.frame_ms_avg = 1000.0 / p->telemetry.presented_fps;
        } else {
            p->telemetry.presented_fps = 0.0;
            p->telemetry.frame_ms_avg = 0.0;
        }
        double max_ms = 0.0;
        for (size_t i = 1u; i < p->ring_len; i++) {
            size_t a = (p->ring_head + i - 1u) % TELEMETRY_RING_CAP;
            size_t b = (p->ring_head + i) % TELEMETRY_RING_CAP;
            uint64_t diff_ns = p->ring[b].ts_ns >= p->ring[a].ts_ns
                ? p->ring[b].ts_ns - p->ring[a].ts_ns
                : 0u;
            double ms = (double)diff_ns / 1e6;
            if (ms > max_ms) max_ms = ms;
        }
        p->telemetry.frame_ms_max = max_ms;
        p->telemetry.late_frames_recent = p->telemetry.late_frames_total - oldest.late_total;
    } else {
        p->telemetry.presented_fps = 0.0;
        p->telemetry.frame_ms_avg = 0.0;
        p->telemetry.frame_ms_max = 0.0;
        p->telemetry.late_frames_recent = 0u;
    }
}

static void record_swap_telemetry_locked(LumenfinWaylandPlayer *p, uint64_t now_ns) {
    if (p->reset_gap_requested) {
        p->ring_head = 0;
        p->ring_len = 0;
        p->telemetry.presented_fps = 0.0;
        p->telemetry.frame_ms_avg = 0.0;
        p->telemetry.frame_ms_max = 0.0;
        p->telemetry.late_frames_recent = 0;
        p->reset_gap_requested = false;
    }

    if (p->ring_len > 0) {
        size_t last_idx = (p->ring_head + p->ring_len - 1u) % TELEMETRY_RING_CAP;
        uint64_t dt_ns = now_ns >= p->ring[last_idx].ts_ns
            ? now_ns - p->ring[last_idx].ts_ns
            : 0u;
        if (dt_ns > GAP_RESET_NS) {
            p->ring_head = 0;
            p->ring_len = 0;
        } else if (p->target_fps > 1.0) {
            double dt_ms = (double)dt_ns / 1e6;
            double threshold_ms = (1000.0 / p->target_fps) * 1.45;
            if (dt_ms > threshold_ms) {
                p->telemetry.late_frames_total += 1u;
            }
        }
    }

    p->telemetry.presented_frames += 1u;

    if (p->ring_len == TELEMETRY_RING_CAP) {
        p->ring_head = (p->ring_head + 1u) % TELEMETRY_RING_CAP;
        p->ring_len -= 1u;
    }
    size_t tail = (p->ring_head + p->ring_len) % TELEMETRY_RING_CAP;
    p->ring[tail].ts_ns = now_ns;
    p->ring[tail].late_total = p->telemetry.late_frames_total;
    p->ring_len += 1u;

    while (p->ring_len > 1u) {
        uint64_t oldest_ns = p->ring[p->ring_head].ts_ns;
        if (now_ns > oldest_ns && (now_ns - oldest_ns) > WINDOW_NS) {
            p->ring_head = (p->ring_head + 1u) % TELEMETRY_RING_CAP;
            p->ring_len -= 1u;
        } else {
            break;
        }
    }
}

static bool init_wayland_and_egl(LumenfinWaylandPlayer *p) {
    p->queue = wl_display_create_queue(p->parent_display);
    if (p->queue == NULL) return false;

    p->wrapped_display = (struct wl_display *)wl_proxy_create_wrapper(p->parent_display);
    if (p->wrapped_display == NULL) return false;
    wl_proxy_set_queue((struct wl_proxy *)p->wrapped_display, p->queue);

    p->registry = wl_display_get_registry(p->wrapped_display);
    if (p->registry == NULL) return false;
    wl_registry_add_listener(p->registry, &registry_listener, p);
    if (wl_display_roundtrip_queue(p->parent_display, p->queue) < 0) return false;
    if (p->compositor == NULL || p->subcompositor == NULL) return false;

    p->video_surface = wl_compositor_create_surface(p->compositor);
    if (p->video_surface == NULL) return false;
    wl_proxy_set_queue((struct wl_proxy *)p->video_surface, p->queue);

    p->subsurface = wl_subcompositor_get_subsurface(
        p->subcompositor,
        p->video_surface,
        p->parent_surface
    );
    if (p->subsurface == NULL) return false;

    wl_subsurface_set_desync(p->subsurface);

    struct wl_region *empty = wl_compositor_create_region(p->compositor);
    if (empty != NULL) {
        wl_surface_set_input_region(p->video_surface, empty);
        wl_region_destroy(empty);
    }

    if (p->viewporter != NULL) {
        p->viewport = lumenfin_wp_viewporter_get_viewport(p->viewporter, p->video_surface);
    }

    apply_wayland_surface_geometry(p, p->geometry, false);
    wl_surface_commit(p->video_surface);
    wl_display_flush(p->parent_display);

    p->egl_window = wl_egl_window_create(
        p->video_surface,
        (int)p->geometry.physical_width,
        (int)p->geometry.physical_height
    );
    if (p->egl_window == NULL) return false;

    p->egl_display = get_wayland_egl_display(p->parent_display);
    if (p->egl_display == EGL_NO_DISPLAY) return false;

    EGLint maj = 0;
    EGLint min = 0;
    if (!eglInitialize(p->egl_display, &maj, &min)) return false;
    if (!eglBindAPI(EGL_OPENGL_API)) return false;

    EGLint cfg_attr[] = {
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT,
        EGL_RED_SIZE, 8,
        EGL_GREEN_SIZE, 8,
        EGL_BLUE_SIZE, 8,
        EGL_ALPHA_SIZE, 0,
        EGL_NONE,
    };
    EGLConfig cfg = NULL;
    EGLint ncfg = 0;
    if (!eglChooseConfig(p->egl_display, cfg_attr, &cfg, 1, &ncfg) || ncfg < 1) {
        return false;
    }

    EGLint ctx_attr_core[] = {
        EGL_CONTEXT_MAJOR_VERSION, 3,
        EGL_CONTEXT_MINOR_VERSION, 2,
        EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
        EGL_NONE,
    };
    p->egl_context = eglCreateContext(p->egl_display, cfg, EGL_NO_CONTEXT, ctx_attr_core);
    if (p->egl_context == EGL_NO_CONTEXT) {
        EGLint ctx_attr_compat[] = {EGL_NONE};
        p->egl_context = eglCreateContext(p->egl_display, cfg, EGL_NO_CONTEXT, ctx_attr_compat);
    }
    if (p->egl_context == EGL_NO_CONTEXT) return false;

    p->egl_surface = eglCreateWindowSurface(
        p->egl_display,
        cfg,
        (EGLNativeWindowType)p->egl_window,
        NULL
    );
    if (p->egl_surface == EGL_NO_SURFACE) return false;

    if (!eglMakeCurrent(p->egl_display, p->egl_surface, p->egl_surface, p->egl_context)) {
        return false;
    }
    (void)eglSwapInterval(p->egl_display, 0);
    return true;
}

static bool init_mpv_renderer(LumenfinWaylandPlayer *p) {
    const char *loc = setlocale(LC_NUMERIC, NULL);
    if (loc == NULL || strcmp(loc, "C") != 0) {
        (void)setlocale(LC_NUMERIC, "C");
    }

    p->mpv = mpv_create();
    if (p->mpv == NULL) return false;

    (void)mpv_set_option_string(p->mpv, "hwdec", p->hwdec_mode);
    (void)mpv_set_option_string(p->mpv, "vd-lavc-threads", "0");
    (void)mpv_set_option_string(p->mpv, "framedrop", "vo");
    (void)mpv_set_option_string(p->mpv, "video-sync", "audio");
    (void)mpv_set_option_string(p->mpv, "network-timeout", "45");

    if (p->config_file != NULL) {
        (void)mpv_load_config_file(p->mpv, p->config_file);
    }
    if (p->no_audio && mpv_set_option_string(p->mpv, "audio", "no") < 0) {
        return false;
    }

    char ipc_opt[48];
    snprintf(ipc_opt, sizeof(ipc_opt), "fd://%d", p->ipc_fd);

    if (mpv_set_option_string(p->mpv, "vo", "libmpv") < 0 ||
        mpv_set_option_string(p->mpv, "idle", "yes") < 0 ||
        mpv_set_option_string(p->mpv, "ytdl", "no") < 0 ||
        mpv_set_option_string(p->mpv, "autoload-files", "no") < 0 ||
        mpv_set_option_string(p->mpv, "terminal", "no") < 0 ||
        mpv_set_option_string(p->mpv, "config", "no") < 0 ||
        mpv_set_option_string(p->mpv, "load-scripts", "no") < 0 ||
        mpv_set_option_string(p->mpv, "input-ipc-client", ipc_opt) < 0 ||
        mpv_initialize(p->mpv) < 0) {
        return false;
    }

    mpv_opengl_init_params gl_init = {
        .get_proc_address = mpv_get_proc_addr,
        .get_proc_address_ctx = NULL,
    };
    mpv_render_param rparams[] = {
        {MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_API_TYPE_OPENGL},
        {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &gl_init},
        {MPV_RENDER_PARAM_WL_DISPLAY, p->parent_display},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    if (mpv_render_context_create(&p->render_ctx, p->mpv, rparams) < 0) {
        return false;
    }
    mpv_render_context_set_update_callback(p->render_ctx, mpv_wakeup_cb, p->mpv);
    return true;
}

static void cleanup_render_resources(LumenfinWaylandPlayer *p) {
    pthread_mutex_lock(&p->lock);
    mpv_handle *mpv_to_destroy = p->mpv;
    p->mpv = NULL;
    pthread_mutex_unlock(&p->lock);

    if (p->render_ctx != NULL) {
        mpv_render_context_free(p->render_ctx);
        p->render_ctx = NULL;
    }
    if (mpv_to_destroy != NULL) {
        mpv_terminate_destroy(mpv_to_destroy);
    }
    if (p->egl_display != EGL_NO_DISPLAY) {
        if (p->egl_surface != EGL_NO_SURFACE || p->egl_context != EGL_NO_CONTEXT) {
            (void)eglMakeCurrent(
                p->egl_display,
                EGL_NO_SURFACE,
                EGL_NO_SURFACE,
                EGL_NO_CONTEXT
            );
        }
        if (p->egl_surface != EGL_NO_SURFACE) {
            (void)eglDestroySurface(p->egl_display, p->egl_surface);
            p->egl_surface = EGL_NO_SURFACE;
        }
        if (p->egl_context != EGL_NO_CONTEXT) {
            (void)eglDestroyContext(p->egl_display, p->egl_context);
            p->egl_context = EGL_NO_CONTEXT;
        }
        // EXTERNAL(Mesa EGL/Wayland): never call eglTerminate on shared wl_display.
        (void)eglReleaseThread();
    }
    if (p->egl_window != NULL) {
        wl_egl_window_destroy(p->egl_window);
        p->egl_window = NULL;
    }
    if (p->viewport != NULL) {
        lumenfin_wp_viewport_destroy(p->viewport);
        p->viewport = NULL;
    }
    if (p->subsurface != NULL) {
        wl_subsurface_destroy(p->subsurface);
        p->subsurface = NULL;
    }
    if (p->video_surface != NULL) {
        wl_surface_destroy(p->video_surface);
        p->video_surface = NULL;
    }
    if (p->viewporter != NULL) {
        lumenfin_wp_viewporter_destroy(p->viewporter);
        p->viewporter = NULL;
    }
    if (p->subcompositor != NULL) {
        wl_subcompositor_destroy(p->subcompositor);
        p->subcompositor = NULL;
    }
    if (p->compositor != NULL) {
        wl_compositor_destroy(p->compositor);
        p->compositor = NULL;
    }
    if (p->registry != NULL) {
        wl_registry_destroy(p->registry);
        p->registry = NULL;
    }
    if (p->wrapped_display != NULL) {
        wl_proxy_wrapper_destroy(p->wrapped_display);
        p->wrapped_display = NULL;
    }
    if (p->parent_display != NULL) {
        wl_display_flush(p->parent_display);
    }
    if (p->queue != NULL) {
        wl_event_queue_destroy(p->queue);
        p->queue = NULL;
    }
}

static void render_current_frame(
    LumenfinWaylandPlayer *p,
    LumenfinWaylandGeometry geom,
    bool is_new_frame
) {
    mpv_opengl_fbo fbo = {
        .fbo = 0,
        .w = (int)geom.physical_width,
        .h = (int)geom.physical_height,
        .internal_format = 0,
    };
    int flip_y = 1;
    int block_for_target = is_new_frame ? 1 : 0;
    mpv_render_param draw_params[] = {
        {MPV_RENDER_PARAM_OPENGL_FBO, &fbo},
        {MPV_RENDER_PARAM_FLIP_Y, &flip_y},
        {MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, &block_for_target},
        {MPV_RENDER_PARAM_INVALID, NULL},
    };
    if (mpv_render_context_render(p->render_ctx, draw_params) < 0) {
        return;
    }
    eglSwapBuffers(p->egl_display, p->egl_surface);
    wl_display_flush(p->parent_display);

    if (!is_new_frame) {
        return;
    }
    mpv_render_context_report_swap(p->render_ctx);
    uint64_t now_ns = monotonic_ns();

    bool notify_first = false;
    LumenfinFirstFrameCallback cb = NULL;
    void *cb_data = NULL;

    pthread_mutex_lock(&p->lock);
    record_swap_telemetry_locked(p, now_ns);
    if (!p->telemetry.first_frame_ready) {
        p->telemetry.first_frame_ready = true;
        notify_first = true;
        cb = p->on_first_frame;
        cb_data = p->on_first_frame_data;
        p->on_first_frame = NULL;
        p->on_first_frame_data = NULL;
    }
    pthread_mutex_unlock(&p->lock);

    if (notify_first && cb != NULL) {
        cb(cb_data, true);
    }
}

static void *player_thread_main(void *arg) {
    LumenfinWaylandPlayer *p = (LumenfinWaylandPlayer *)arg;
    bool ok = init_wayland_and_egl(p) && init_mpv_renderer(p);

    pthread_mutex_lock(&p->lock);
    p->start_ok = ok;
    p->start_done = true;
    pthread_cond_signal(&p->start_cv);
    pthread_mutex_unlock(&p->lock);

    if (!ok) {
        cleanup_render_resources(p);
        return NULL;
    }

    bool has_rendered = false;
    bool force_redraw = false;

    while (!atomic_load_explicit(&p->stop_requested, memory_order_acquire)) {
        const mpv_event *event = mpv_wait_event(p->mpv, -1.0);
        if (atomic_load_explicit(&p->stop_requested, memory_order_acquire) ||
            event->event_id == MPV_EVENT_SHUTDOWN) {
            break;
        }

        (void)wl_display_dispatch_queue_pending(p->parent_display, p->queue);

        bool geom_changed = false;
        bool size_changed = false;
        LumenfinWaylandGeometry geom;
        pthread_mutex_lock(&p->lock);
        if (p->geometry_dirty) {
            LumenfinWaylandGeometry next_geom = p->pending_geometry;
            size_changed = next_geom.physical_width != p->geometry.physical_width ||
                next_geom.physical_height != p->geometry.physical_height ||
                next_geom.logical_width != p->geometry.logical_width ||
                next_geom.logical_height != p->geometry.logical_height ||
                next_geom.buffer_scale != p->geometry.buffer_scale;
            bool pos_changed = next_geom.x != p->geometry.x || next_geom.y != p->geometry.y;
            bool z_changed = next_geom.above != p->geometry.above;
            p->geometry = next_geom;
            p->geometry_dirty = false;
            geom_changed = size_changed || pos_changed || z_changed;
        }
        geom = p->geometry;
        pthread_mutex_unlock(&p->lock);

        if (geom_changed) {
            apply_wayland_surface_geometry(p, geom, !has_rendered || !size_changed);
            if (size_changed && has_rendered) {
                force_redraw = true;
            }
        }

        uint64_t update_flags = mpv_render_context_update(p->render_ctx);
        bool has_new_frame = (update_flags & MPV_RENDER_UPDATE_FRAME) != 0;
        if (has_new_frame || (force_redraw && has_rendered)) {
            render_current_frame(p, geom, has_new_frame);
            has_rendered = true;
            force_redraw = false;
        }
    }

    cleanup_render_resources(p);
    return NULL;
}

LumenfinWaylandPlayer *lumenfin_wayland_player_start(const LumenfinWaylandConfig *cfg) {
    if (cfg == NULL || cfg->wl_display == NULL || cfg->wl_surface == NULL ||
        cfg->ipc_fd < 0 || cfg->hwdec_mode == NULL) {
        return NULL;
    }

    LumenfinWaylandPlayer *p = calloc(1u, sizeof(*p));
    if (p == NULL) return NULL;

    p->parent_display = (struct wl_display *)cfg->wl_display;
    p->parent_surface = (struct wl_surface *)cfg->wl_surface;
    p->ipc_fd = cfg->ipc_fd;
    p->hwdec_mode = strdup(cfg->hwdec_mode);
    p->config_file = cfg->config_file != NULL ? strdup(cfg->config_file) : NULL;
    p->no_audio = cfg->no_audio;
    p->on_first_frame = cfg->on_first_frame;
    p->on_first_frame_data = cfg->on_first_frame_data;
    p->egl_display = EGL_NO_DISPLAY;
    p->egl_context = EGL_NO_CONTEXT;
    p->egl_surface = EGL_NO_SURFACE;
    p->geometry = sanitize_geometry(cfg->geometry);
    p->pending_geometry = p->geometry;
    atomic_init(&p->stop_requested, false);

    if (p->hwdec_mode == NULL || (cfg->config_file != NULL && p->config_file == NULL)) {
        free(p->hwdec_mode);
        free(p->config_file);
        free(p);
        return NULL;
    }

    pthread_mutex_init(&p->lock, NULL);
    pthread_cond_init(&p->start_cv, NULL);

    if (pthread_create(&p->thread, NULL, player_thread_main, p) != 0) {
        pthread_cond_destroy(&p->start_cv);
        pthread_mutex_destroy(&p->lock);
        free(p->hwdec_mode);
        free(p->config_file);
        free(p);
        return NULL;
    }
    p->thread_started = true;

    pthread_mutex_lock(&p->lock);
    while (!p->start_done) {
        pthread_cond_wait(&p->start_cv, &p->lock);
    }
    bool ok = p->start_ok;
    pthread_mutex_unlock(&p->lock);

    if (!ok) {
        pthread_join(p->thread, NULL);
        p->thread_started = false;
        pthread_cond_destroy(&p->start_cv);
        pthread_mutex_destroy(&p->lock);
        free(p->hwdec_mode);
        free(p->config_file);
        free(p);
        return NULL;
    }

    return p;
}

void lumenfin_wayland_player_set_geometry(
    LumenfinWaylandPlayer *player,
    LumenfinWaylandGeometry geom
) {
    if (player == NULL) return;
    geom = sanitize_geometry(geom);
    pthread_mutex_lock(&player->lock);
    player->pending_geometry = geom;
    player->geometry_dirty = true;
    if (player->mpv != NULL) {
        mpv_wakeup(player->mpv);
    }
    pthread_mutex_unlock(&player->lock);
}

void lumenfin_wayland_player_set_target_fps(
    LumenfinWaylandPlayer *player,
    double target_fps
) {
    if (player == NULL) return;
    pthread_mutex_lock(&player->lock);
    player->target_fps = isfinite(target_fps) && target_fps > 0.0 ? target_fps : 0.0;
    pthread_mutex_unlock(&player->lock);
}

void lumenfin_wayland_player_reset_gap(LumenfinWaylandPlayer *player) {
    if (player == NULL) return;
    pthread_mutex_lock(&player->lock);
    player->reset_gap_requested = true;
    player->ring_head = 0;
    player->ring_len = 0;
    player->telemetry.presented_fps = 0.0;
    player->telemetry.frame_ms_avg = 0.0;
    player->telemetry.frame_ms_max = 0.0;
    player->telemetry.late_frames_recent = 0u;
    pthread_mutex_unlock(&player->lock);
}

void lumenfin_wayland_player_telemetry(
    LumenfinWaylandPlayer *player,
    LumenfinWaylandTelemetry *out
) {
    if (out == NULL) return;
    memset(out, 0, sizeof(*out));
    if (player == NULL) return;
    pthread_mutex_lock(&player->lock);
    if (!player->reset_gap_requested && player->ring_len > 0u) {
        size_t last_idx = (player->ring_head + player->ring_len - 1u) % TELEMETRY_RING_CAP;
        compute_window_telemetry_locked(player, player->ring[last_idx].ts_ns);
    }
    *out = player->telemetry;
    pthread_mutex_unlock(&player->lock);
}

static void lumenfin_wayland_player_stop(LumenfinWaylandPlayer *player) {
    if (player == NULL) return;
    atomic_store_explicit(&player->stop_requested, true, memory_order_release);
    pthread_mutex_lock(&player->lock);
    if (player->mpv != NULL) {
        mpv_wakeup(player->mpv);
    }
    pthread_mutex_unlock(&player->lock);
    if (player->thread_started) {
        pthread_join(player->thread, NULL);
        player->thread_started = false;
    }
}

void lumenfin_wayland_player_destroy(LumenfinWaylandPlayer *player) {
    if (player == NULL) return;
    lumenfin_wayland_player_stop(player);
    if (player->on_first_frame != NULL) {
        player->on_first_frame(player->on_first_frame_data, false);
        player->on_first_frame = NULL;
        player->on_first_frame_data = NULL;
    }
    pthread_cond_destroy(&player->start_cv);
    pthread_mutex_destroy(&player->lock);
    free(player->hwdec_mode);
    free(player->config_file);
    free(player);
}
