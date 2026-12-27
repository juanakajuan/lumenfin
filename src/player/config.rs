use crate::store::{
    AudioChannels, AudioLeveler, HwdecMode, PlayerPrefs, SUB_OFFSET_MAX, SUB_OFFSET_MIN,
    SUB_SIZE_MAX, SUB_SIZE_MIN, normalize_css_hex,
};
use serde_json::json;
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LaunchOptions {
    pub(super) headless: bool,
    pub(super) ipc_read_timeout: Option<Duration>,
}

impl LaunchOptions {
    pub(super) fn production() -> Self {
        Self {
            headless: false,
            ipc_read_timeout: None,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(embedded: bool) -> Self {
        Self {
            headless: true,
            ipc_read_timeout: Some(Duration::from_secs(if embedded { 45 } else { 5 })),
        }
    }
}

impl AudioLeveler {
    pub fn mpv_af(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::Light => {
                "lavfi=[acompressor=threshold=-20dB:ratio=2.5:attack=25:release=350:makeup=1.6:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
            Self::Medium => {
                "lavfi=[acompressor=threshold=-24dB:ratio=4:attack=25:release=350:makeup=2.5:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
            Self::Strong => {
                "lavfi=[acompressor=threshold=-28dB:ratio=6:attack=25:release=350:makeup=3.5:knee=6:link=maximum,equalizer=f=2500:t=o:w=1.5:g=2.5,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
            }
        }
    }
}

impl AudioChannels {
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Stereo => "stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }
}

impl HwdecMode {
    pub fn mpv_embedded_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-copy-safe",
            Self::Off => "no",
            Self::Vaapi => "vaapi-copy",
            Self::Nvdec => "nvdec-copy",
        }
    }

    pub fn mpv_external_value(self) -> &'static str {
        match self {
            Self::Auto => "auto-safe",
            Self::Off => "no",
            Self::Vaapi => "vaapi",
            Self::Nvdec => "nvdec",
        }
    }
}

// EXTERNAL(mpv https://mpv.io/manual/stable/): 8-digit mpv colors use #AARRGGBB (alpha first), opposite CSS #RRGGBBAA.
pub fn css_hex_to_mpv_argb(hex: &str) -> String {
    let Some(normalized) = normalize_css_hex(hex) else {
        return "#FFFFFF".to_owned();
    };
    let digits = &normalized[1..];
    if digits.len() == 8 {
        let rgb = &digits[0..6];
        let alpha = &digits[6..8];
        format!("#{alpha}{rgb}")
    } else {
        normalized
    }
}

fn join_mpv_langs(primary: &str, secondary: &str) -> String {
    let p = primary.trim();
    let s = secondary.trim();
    match (p.is_empty(), s.is_empty()) {
        (true, true) => String::new(),
        (false, true) => p.to_owned(),
        (true, false) => s.to_owned(),
        (false, false) if p.eq_ignore_ascii_case(s) => p.to_owned(),
        (false, false) => format!("{p},{s}"),
    }
}

impl PlayerPrefs {
    pub fn mpv_slang(&self, primary: &str) -> String {
        join_mpv_langs(primary, &self.secondary_sub_language)
    }

    pub fn mpv_alang(&self, primary: &str) -> String {
        join_mpv_langs(primary, &self.secondary_audio_language)
    }

    pub fn mpv_sub_pos(&self) -> i64 {
        100 - i64::from(self.sub_offset_pct.clamp(SUB_OFFSET_MIN, SUB_OFFSET_MAX))
    }

    pub fn mpv_sub_scale(&self) -> f64 {
        f64::from(self.sub_size_pct.clamp(SUB_SIZE_MIN, SUB_SIZE_MAX)) / 100.0
    }

    pub fn mpv_sub_ass_override(&self) -> &'static str {
        if self.ass_styling { "no" } else { "force" }
    }

    pub fn mpv_sub_color(&self) -> String {
        css_hex_to_mpv_argb(&self.sub_color)
    }

    pub fn subtitle_back_color_css(&self) -> String {
        if self.has_subtitle_background() {
            self.sub_bg_color.clone()
        } else if self.sub_drop_shadow {
            "#000000BD".to_owned()
        } else {
            "#00000000".to_owned()
        }
    }

    pub fn mpv_sub_back_color(&self) -> String {
        css_hex_to_mpv_argb(&self.subtitle_back_color_css())
    }

    pub fn mpv_sub_border_color(&self) -> String {
        css_hex_to_mpv_argb(&self.sub_outline_color)
    }

    pub fn mpv_sub_font(&self) -> &'static str {
        self.sub_font.mpv_font()
    }

    pub fn mpv_sub_border_size(&self) -> f64 {
        if self.subtitle_outline_enabled() {
            self.sub_outline_thickness.mpv_size()
        } else {
            0.0
        }
    }

    pub fn mpv_sub_shadow_offset(&self) -> f64 {
        if self.has_subtitle_background() || self.sub_drop_shadow {
            1.5
        } else {
            0.0
        }
    }

    pub fn mpv_sub_border_style(&self) -> &'static str {
        if self.has_subtitle_background() {
            "background-box"
        } else {
            "outline-and-shadow"
        }
    }

    pub fn mpv_af(&self) -> &'static str {
        self.audio_leveler.mpv_af()
    }
}

pub fn custom_mpv_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|base| base.join("lumenfin").join("mpv.conf"))
}

pub fn ensure_custom_mpv_config_file(path: &Path) -> Result<(), String> {
    const STARTER: &str = "# Lumenfin custom mpv.conf\n# Applied on next playback.\n";

    if !path.is_absolute() {
        return Err("Custom mpv config path must be absolute.".to_owned());
    }
    let Some(parent) = path.parent() else {
        return Err("Custom mpv config path must point to a file.".to_owned());
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)
        .map_err(|_| "Cannot create your Lumenfin config folder.".to_owned())?;

    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(mut file) => {
            if file
                .write_all(STARTER.as_bytes())
                .and_then(|()| file.sync_all())
                .is_err()
            {
                let _ = fs::remove_file(path);
                return Err("Cannot write your custom mpv config file.".to_owned());
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if path.is_file() {
                Ok(())
            } else {
                Err("Custom mpv config path must be a regular file.".to_owned())
            }
        }
        Err(_) => Err("Cannot create your custom mpv config file.".to_owned()),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackConfig {
    pub language: String,
    pub prefs: PlayerPrefs,
    pub custom_mpv_config_path: Option<PathBuf>,
}

impl PlaybackConfig {
    pub(super) fn startup_commands(&self) -> Vec<serde_json::Value> {
        let prefs = &self.prefs;
        let mut cmds = Vec::with_capacity(18);
        let slang = prefs.mpv_slang(&self.language);
        if !slang.is_empty() {
            let langs: Vec<&str> = slang.split(',').collect();
            cmds.push(json!(["set_property", "slang", langs]));
        }
        let alang = prefs.mpv_alang(&self.language);
        if !alang.is_empty() {
            let langs: Vec<&str> = alang.split(',').collect();
            cmds.push(json!(["set_property", "alang", langs]));
        }
        cmds.push(json!(["set_property", "sub-scale", prefs.mpv_sub_scale()]));
        cmds.push(json!(["set_property", "sub-pos", prefs.mpv_sub_pos()]));
        cmds.push(json!(["set_property", "sub-font", prefs.mpv_sub_font()]));
        cmds.push(json!(["set_property", "sub-color", prefs.mpv_sub_color()]));
        cmds.push(json!([
            "set_property",
            "sub-back-color",
            prefs.mpv_sub_back_color()
        ]));
        cmds.push(json!([
            "set_property",
            "sub-border-color",
            prefs.mpv_sub_border_color()
        ]));
        cmds.push(json!([
            "set_property",
            "sub-border-size",
            prefs.mpv_sub_border_size()
        ]));
        cmds.push(json!([
            "set_property",
            "sub-border-style",
            prefs.mpv_sub_border_style()
        ]));
        cmds.push(json!([
            "set_property",
            "sub-shadow-offset",
            prefs.mpv_sub_shadow_offset()
        ]));
        cmds.push(json!(["set_property", "sub-bold", prefs.sub_bold]));
        cmds.push(json!([
            "set_property",
            "sub-ass-override",
            prefs.mpv_sub_ass_override()
        ]));
        cmds.push(json!(["set_property", "speed", prefs.playback_speed]));
        cmds.push(json!(["set_property", "volume", prefs.volume]));
        if !prefs.custom_mpv_config || prefs.audio_leveler != AudioLeveler::Off {
            cmds.push(json!(["set_property", "af", prefs.mpv_af()]));
        }
        if !prefs.custom_mpv_config || prefs.audio_channels != AudioChannels::Auto {
            cmds.push(json!([
                "set_property",
                "audio-channels",
                prefs.audio_channels.mpv_value()
            ]));
        }
        cmds
    }
}

pub(super) fn resolve_custom_mpv_config_path(
    enabled: bool,
    candidate: Option<PathBuf>,
) -> Option<PathBuf> {
    if !enabled {
        return None;
    }
    candidate.filter(|path| {
        path.is_absolute()
            && std::fs::metadata(path).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o022 == 0
            })
    })
}

pub(super) fn build_embedded_video_command(
    shm_path: Option<&Path>,
    hwdec_mode: HwdecMode,
    custom_config: Option<&Path>,
    launch: LaunchOptions,
) -> io::Result<Command> {
    let helper = std::env::current_exe()?.with_file_name("lumenfin-video");
    let mut child = if helper.is_file() {
        Command::new(helper)
    } else {
        Command::new(env!("LUMENFIN_RENDERER"))
    };
    if let Some(shm) = shm_path {
        child.arg("--shm").arg(shm);
    }
    child.arg("--hwdec").arg(hwdec_mode.mpv_embedded_value());
    if let Some(config_path) = custom_config {
        child.arg("--config-file").arg(config_path);
    }
    if launch.headless {
        child.arg("--no-audio");
    }
    child.stdout(Stdio::piped());
    Ok(child)
}

pub(super) fn build_external_mpv_command(
    hwdec_mode: HwdecMode,
    custom_config: Option<&Path>,
    launch: LaunchOptions,
) -> Command {
    let mut child = Command::new("mpv");
    child.args(["--network-timeout=45", "--title=Lumenfin"]);
    child.arg(format!("--hwdec={}", hwdec_mode.mpv_external_value()));
    if let Some(path) = custom_config {
        let mut include_arg = OsString::from("--include=");
        include_arg.push(path.as_os_str());
        child.arg(include_arg);
    }
    child
        .args([
            "--no-terminal",
            "--no-config",
            "--no-load-scripts",
            "--idle=yes",
            "--input-ipc-client=fd://0",
            "--no-ytdl",
            "--no-autoload-files",
        ])
        .stdout(Stdio::null());
    if launch.headless {
        child.args(["--vo=null", "--ao=null"]);
    }
    child
}
