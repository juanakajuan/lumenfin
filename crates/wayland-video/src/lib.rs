use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::{
    ffi::{CString, c_char, c_int, c_void},
    os::fd::{AsRawFd, OwnedFd},
    path::Path,
    ptr::NonNull,
    sync::{Arc, Mutex},
};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RawWaylandGeometry {
    x: i32,
    y: i32,
    logical_width: u32,
    logical_height: u32,
    physical_width: u32,
    physical_height: u32,
    buffer_scale: i32,
    above: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct RawWaylandTelemetry {
    presented_frames: u64,
    presented_fps: f64,
    frame_ms_avg: f64,
    frame_ms_max: f64,
    late_frames_recent: u64,
    late_frames_total: u64,
    first_frame_ready: bool,
}

type FirstFrameCallback = Option<unsafe extern "C" fn(*mut c_void, bool)>;

#[repr(C)]
struct RawWaylandConfig {
    wl_display: *mut c_void,
    wl_surface: *mut c_void,
    geometry: RawWaylandGeometry,
    ipc_fd: c_int,
    hwdec_mode: *const c_char,
    config_file: *const c_char,
    no_audio: bool,
    on_first_frame: FirstFrameCallback,
    on_first_frame_data: *mut c_void,
}

#[repr(C)]
struct OpaqueWaylandPlayer {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn lumenfin_wayland_player_start(cfg: *const RawWaylandConfig) -> *mut OpaqueWaylandPlayer;
    fn lumenfin_wayland_player_set_geometry(
        player: *mut OpaqueWaylandPlayer,
        geom: RawWaylandGeometry,
    );
    fn lumenfin_wayland_player_set_target_fps(player: *mut OpaqueWaylandPlayer, target_fps: f64);
    fn lumenfin_wayland_player_reset_gap(player: *mut OpaqueWaylandPlayer);
    fn lumenfin_wayland_player_telemetry(
        player: *mut OpaqueWaylandPlayer,
        out: *mut RawWaylandTelemetry,
    );
    fn lumenfin_wayland_player_stop(player: *mut OpaqueWaylandPlayer);
    fn lumenfin_wayland_player_destroy(player: *mut OpaqueWaylandPlayer);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceGeometry {
    pub x: i32,
    pub y: i32,
    pub logical_width: u32,
    pub logical_height: u32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub buffer_scale: i32,
    pub above: bool,
}

impl Default for SurfaceGeometry {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            logical_width: 1280,
            logical_height: 720,
            physical_width: 1280,
            physical_height: 720,
            buffer_scale: 1,
            above: false,
        }
    }
}

impl SurfaceGeometry {
    pub fn sanitized(self) -> Self {
        Self {
            x: self.x,
            y: self.y,
            logical_width: self.logical_width.clamp(1, 16_384),
            logical_height: self.logical_height.clamp(1, 16_384),
            physical_width: self.physical_width.clamp(1, 16_384),
            physical_height: self.physical_height.clamp(1, 16_384),
            buffer_scale: self.buffer_scale.clamp(1, 16),
            above: self.above,
        }
    }

    fn into_raw(self) -> RawWaylandGeometry {
        let s = self.sanitized();
        RawWaylandGeometry {
            x: s.x,
            y: s.y,
            logical_width: s.logical_width,
            logical_height: s.logical_height,
            physical_width: s.physical_width,
            physical_height: s.physical_height,
            buffer_scale: s.buffer_scale,
            above: s.above,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NativeFrameTelemetry {
    pub presented_frames: u64,
    pub presented_fps: f64,
    pub frame_ms_avg: f64,
    pub frame_ms_max: f64,
    pub late_frames_recent: u64,
    pub late_frames_total: u64,
    pub first_frame_ready: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct WaylandTarget {
    display: NonNull<c_void>,
    surface: NonNull<c_void>,
}

// EXTERNAL(wayland-client): GPUI exposes raw wl_display/wl_surface pointers for the parent window lifetime; consumer shutdowns join before Window drops.
unsafe impl Send for WaylandTarget {}
unsafe impl Sync for WaylandTarget {}

impl WaylandTarget {
    pub fn from_window<W: HasWindowHandle + HasDisplayHandle>(window: &W) -> Option<Self> {
        let win_handle = window.window_handle().ok()?;
        let disp_handle = window.display_handle().ok()?;
        match (disp_handle.as_raw(), win_handle.as_raw()) {
            (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) => Some(Self {
                display: d.display,
                surface: w.surface,
            }),
            _ => None,
        }
    }
}

struct FirstFrameHook {
    callback: Box<dyn FnOnce() + Send + 'static>,
}

unsafe extern "C" fn invoke_first_frame(user_data: *mut c_void, invoke: bool) {
    if user_data.is_null() {
        return;
    }
    let hook = unsafe { Box::from_raw(user_data.cast::<FirstFrameHook>()) };
    if invoke {
        (hook.callback)();
    }
}

struct PlayerPtr {
    raw: NonNull<OpaqueWaylandPlayer>,
}

unsafe impl Send for PlayerPtr {}

struct WaylandPlayerInner {
    player: Mutex<Option<PlayerPtr>>,
    _ipc_fd: OwnedFd,
}

impl Drop for WaylandPlayerInner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl WaylandPlayerInner {
    fn shutdown(&self) {
        let mut guard = self.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.take() {
            unsafe {
                lumenfin_wayland_player_destroy(ptr.raw.as_ptr());
            }
        }
    }
}

#[derive(Clone)]
pub struct WaylandVideoHandle {
    inner: Arc<WaylandPlayerInner>,
}

impl WaylandVideoHandle {
    pub fn start(
        target: WaylandTarget,
        geometry: SurfaceGeometry,
        ipc_fd: OwnedFd,
        hwdec_mode: &str,
        config_file: Option<&Path>,
        no_audio: bool,
        on_first_frame: impl FnOnce() + Send + 'static,
    ) -> Result<Self, String> {
        let c_hwdec = CString::new(hwdec_mode)
            .map_err(|_| "Hardware decode mode contains an interior null byte.".to_owned())?;
        let c_config = match config_file {
            Some(path) => {
                let s = path
                    .to_str()
                    .ok_or_else(|| "Custom mpv config path is not valid UTF-8.".to_owned())?;
                Some(CString::new(s).map_err(|_| {
                    "Custom mpv config path contains an interior null byte.".to_owned()
                })?)
            }
            None => None,
        };

        let hook_ptr = Box::into_raw(Box::new(FirstFrameHook {
            callback: Box::new(on_first_frame),
        }));

        let cfg = RawWaylandConfig {
            wl_display: target.display.as_ptr(),
            wl_surface: target.surface.as_ptr(),
            geometry: geometry.into_raw(),
            ipc_fd: ipc_fd.as_raw_fd(),
            hwdec_mode: c_hwdec.as_ptr(),
            config_file: c_config.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            no_audio,
            on_first_frame: Some(invoke_first_frame),
            on_first_frame_data: hook_ptr.cast(),
        };

        let started = unsafe { lumenfin_wayland_player_start(&cfg) };
        let Some(raw) = NonNull::new(started) else {
            drop(unsafe { Box::from_raw(hook_ptr) });
            return Err("Could not initialize Wayland EGL video output.".to_owned());
        };

        Ok(Self {
            inner: Arc::new(WaylandPlayerInner {
                player: Mutex::new(Some(PlayerPtr { raw })),
                _ipc_fd: ipc_fd,
            }),
        })
    }

    pub fn set_geometry(&self, geometry: SurfaceGeometry) {
        let raw_geom = geometry.into_raw();
        let guard = self.inner.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.as_ref() {
            unsafe {
                lumenfin_wayland_player_set_geometry(ptr.raw.as_ptr(), raw_geom);
            }
        }
    }

    pub fn set_target_fps(&self, target_fps: f64) {
        let guard = self.inner.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.as_ref() {
            unsafe {
                lumenfin_wayland_player_set_target_fps(ptr.raw.as_ptr(), target_fps);
            }
        }
    }

    pub fn reset_telemetry_gap(&self) {
        let guard = self.inner.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.as_ref() {
            unsafe {
                lumenfin_wayland_player_reset_gap(ptr.raw.as_ptr());
            }
        }
    }

    pub fn telemetry(&self) -> NativeFrameTelemetry {
        let mut raw_out = RawWaylandTelemetry::default();
        let guard = self.inner.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.as_ref() {
            unsafe {
                lumenfin_wayland_player_telemetry(ptr.raw.as_ptr(), &mut raw_out);
            }
        }
        NativeFrameTelemetry {
            presented_frames: raw_out.presented_frames,
            presented_fps: raw_out.presented_fps,
            frame_ms_avg: raw_out.frame_ms_avg,
            frame_ms_max: raw_out.frame_ms_max,
            late_frames_recent: raw_out.late_frames_recent,
            late_frames_total: raw_out.late_frames_total,
            first_frame_ready: raw_out.first_frame_ready,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.telemetry().first_frame_ready
    }

    pub fn stop(&self) {
        let guard = self.inner.player.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ptr) = guard.as_ref() {
            unsafe {
                lumenfin_wayland_player_stop(ptr.raw.as_ptr());
            }
        }
    }

    pub fn shutdown(&self) {
        self.inner.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::{NativeFrameTelemetry, SurfaceGeometry};

    #[test]
    fn surface_geometry_sanitizes_bounds_and_scale() {
        let zeroed = SurfaceGeometry {
            x: -12,
            y: 24,
            logical_width: 0,
            logical_height: 0,
            physical_width: 0,
            physical_height: 99_999,
            buffer_scale: 0,
            above: true,
        }
        .sanitized();
        assert_eq!(zeroed.x, -12);
        assert_eq!(zeroed.y, 24);
        assert_eq!(zeroed.logical_width, 1);
        assert_eq!(zeroed.logical_height, 1);
        assert_eq!(zeroed.physical_width, 1);
        assert_eq!(zeroed.physical_height, 16_384);
        assert_eq!(zeroed.buffer_scale, 1);
        assert!(zeroed.above);

        let oversized_scale = SurfaceGeometry {
            buffer_scale: 99,
            ..SurfaceGeometry::default()
        }
        .sanitized();
        assert_eq!(oversized_scale.buffer_scale, 16);
    }

    #[test]
    fn native_telemetry_defaults_to_zero() {
        let telemetry = NativeFrameTelemetry::default();
        assert_eq!(telemetry.presented_frames, 0);
        assert_eq!(telemetry.presented_fps, 0.0);
        assert_eq!(telemetry.late_frames_recent, 0);
        assert_eq!(telemetry.late_frames_total, 0);
        assert!(!telemetry.first_frame_ready);
    }
}
