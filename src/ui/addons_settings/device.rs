use super::widgets::{
    DisabledPillStyle, EnumPillRow, disabled_pill, settings_enum_pill_row, settings_group,
    settings_option_pill, settings_page_header, settings_row, settings_row_with_dimmed,
    settings_stacked_row, shortcut_row,
};
use crate::{
    ActiveInput, Dropdown, Session, SettingsSection,
    discord::{self, ClientIdSource, Status as DiscordStatus},
    store::{AudioChannels, HwdecMode, TorrentProfile, display_path_with_tilde},
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

impl Session {
    pub(super) fn render_settings_device(&self, cx: &Context<Self>) -> Div {
        let prefs = self.data.player_prefs.sanitized();
        let config_display =
            crate::player::custom_mpv_config_path().map(|p| display_path_with_tilde(&p));
        let custom_config_note = match (prefs.custom_mpv_config, config_display.as_deref()) {
            (true, Some(display)) => {
                format!("Custom mpv.conf ({display}) is enabled for both modes.")
            }
            (true, None) => {
                "Custom mpv.conf is enabled, but the config directory is unavailable on this system."
                    .to_owned()
            }
            (false, _) => "Custom mpv.conf is disabled.".to_owned(),
        };
        let hw_note_text = format!(
            "Embedded playback uses zero-copy Wayland EGL GPU video with hwdec={} (or lumenfin-video shared memory with hwdec={} fallback). External mpv mode (Player → Use Separate External mpv Window) launches standalone mpv with hwdec={}. {custom_config_note}",
            prefs.hwdec_mode.mpv_external_value(),
            prefs.hwdec_mode.mpv_embedded_value(),
            prefs.hwdec_mode.mpv_external_value(),
        );
        let hw_note = row()
            .w_full()
            .flex_wrap()
            .p(sp(14.))
            .gap(sp(12.))
            .rounded(sp(12.))
            .bg(ca(ACCENT_SOFT))
            .border_1()
            .border_color(ca(ACCENT_BORDER))
            .child(icons::icon(icons::TV, 18., ch(ACCENT)))
            .child(
                div()
                    .flex_1()
                    .min_w(sp(200.))
                    .text_xs()
                    .text_color(ca(FG_PRIMARY))
                    .child(hw_note_text),
            )
            .child(
                surface_pill_btn("device-open-player", None, "Player Settings", cx, |s, _| {
                    s.screen.settings_section = SettingsSection::Player;
                    s.active_input = ActiveInput::None;
                })
                .tip("Open Player settings"),
            );

        let audio_channels_subtitle =
            format!("{} · Applies live", prefs.audio_channels.description());
        let audio_channels_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-audio-channels",
                title: "Audio Channels",
                subtitle: &audio_channels_subtitle,
                tip_prefix: "Audio channels",
                options: &AudioChannels::ALL,
                selected: prefs.audio_channels,
                label: AudioChannels::label,
                description: AudioChannels::description,
                on_select: Session::set_audio_channels,
            },
            cx,
        );

        let hwdec_subtitle = format!(
            "{} (embedded: {}, external: {}) · Applies on next playback",
            prefs.hwdec_mode.description(),
            prefs.hwdec_mode.mpv_embedded_value(),
            prefs.hwdec_mode.mpv_external_value(),
        );
        let hwdec_row = settings_enum_pill_row(
            EnumPillRow {
                id_prefix: "set-hwdec-mode",
                title: "Hardware-Accelerated Decoding",
                subtitle: &hwdec_subtitle,
                tip_prefix: "Hardware decoding",
                options: &HwdecMode::ALL,
                selected: prefs.hwdec_mode,
                label: HwdecMode::label,
                description: HwdecMode::description,
                on_select: Session::set_hwdec_mode,
            },
            cx,
        );

        let (custom_mpv_subtitle, custom_mpv_unavailable, open_config_btn) = match config_display
            .as_deref()
        {
            Some(display) => (
                format!("Load {display} on next playback; core playback options stay protected"),
                false,
                surface_pill_btn(
                    "open-custom-mpv-config",
                    None,
                    "Open Config",
                    cx,
                    |s, cx| s.open_custom_mpv_config(cx),
                )
                .tip("Create if needed and open mpv.conf")
                .into_any_element(),
            ),
            None => (
                "Config directory unavailable on this system".to_owned(),
                true,
                disabled_pill(
                    "open-custom-mpv-config",
                    None,
                    "Open Config",
                    DisabledPillStyle::SURFACE,
                )
                .tip("Config directory unavailable on this system")
                .into_any_element(),
            ),
        };

        let playback_group = settings_group(
            "Playback",
            vec![
                audio_channels_row.into_any_element(),
                hwdec_row.into_any_element(),
                settings_row(
                    "Pause on Minimize",
                    Some("Pause embedded playback automatically when the window is minimized or hidden"),
                    toggle_switch(
                        "set-pause-on-minimize",
                        prefs.pause_on_minimize,
                        cx,
                        |s, _| {
                            let next = !s.data.player_prefs.pause_on_minimize;
                            s.set_pause_on_minimize(next);
                        },
                    )
                    .tip(if prefs.pause_on_minimize {
                        "Disable automatic pause on minimize"
                    } else {
                        "Pause embedded playback when minimized"
                    }),
                )
                .into_any_element(),
                settings_row_with_dimmed(
                    "Custom MPV Config",
                    Some(&custom_mpv_subtitle),
                    custom_mpv_unavailable,
                    row()
                        .gap(sp(10.))
                        .child(open_config_btn)
                        .child(
                            toggle_switch(
                                "set-custom-mpv-config",
                                prefs.custom_mpv_config,
                                cx,
                                |s, _| {
                                    let next = !s.data.player_prefs.custom_mpv_config;
                                    s.set_custom_mpv_config(next);
                                },
                            )
                            .tip(if prefs.custom_mpv_config {
                                "Disable loading custom mpv.conf"
                            } else {
                                "Enable loading custom mpv.conf"
                            }),
                        ),
                )
                .into_any_element(),
            ],
        );

        let discord_id_source = discord::current_client_id_source(&self.data.discord_client_id);
        let discord_env_override = matches!(
            discord_id_source,
            ClientIdSource::EnvOverride(_) | ClientIdSource::InvalidEnvOverride
        );
        let discord_status_pill =
            (self.data.discord_rich_presence || discord_env_override).then(|| {
                match &self.discord_status {
                    DiscordStatus::Connected => {
                        status_badge("Connected", ACTION_SOFT, ACTION_BORDER, ch(ACTION))
                    }
                    DiscordStatus::WaitingForDiscord => status_badge(
                        "Waiting for Discord",
                        ACCENT_SOFT,
                        ACCENT_BORDER,
                        ch(ACCENT),
                    ),
                    DiscordStatus::NeedsClientId => {
                        status_badge("App ID required", WARNING_SOFT, WARNING_BORDER, ch(WARNING))
                    }
                    DiscordStatus::InvalidClientId => {
                        status_badge("Invalid App ID", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                    }
                    DiscordStatus::Error(_) => {
                        status_badge("Connection error", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                    }
                    DiscordStatus::Disabled => match discord_id_source {
                        ClientIdSource::InvalidEnvOverride => {
                            status_badge("Invalid env ID", DANGER_SOFT, DANGER_BORDER, ch(DANGER))
                        }
                        _ => status_badge("Off", SURFACE_HOVER, BORDER_SUBTLE, cha(FG_SECONDARY)),
                    },
                }
            });
        let discord_row_subtitle = match &self.discord_status {
            DiscordStatus::Error(err) => format!("Discord IPC error: {err}"),
            _ => {
                "Show Lumenfin with your current title, episode, progress, and IMDb link on Discord"
                    .to_owned()
            }
        };

        let discord_id_focused = self.active_input == ActiveInput::DiscordClientId;
        let discord_id_display = if self.discord_client_id_input.is_empty() {
            if discord_id_focused {
                "│".to_owned()
            } else {
                "e.g. 1234567890123456789".to_owned()
            }
        } else if discord_id_focused {
            format!("{}│", self.discord_client_id_input)
        } else {
            self.discord_client_id_input.clone()
        };
        let discord_id_subtitle = match discord_id_source {
            ClientIdSource::EnvOverride(_) => {
                "Using LUMENFIN_DISCORD_CLIENT_ID from the environment; saved value applies when unset"
            }
            ClientIdSource::InvalidEnvOverride => {
                "LUMENFIN_DISCORD_CLIENT_ID is invalid; fix or unset it to use a saved Application ID"
            }
            _ => {
                "Name your app \"Lumenfin\" at discord.com/developers/applications, then paste its Application ID (or set LUMENFIN_DISCORD_CLIENT_ID)"
            }
        };
        let discord_env_badge = discord_env_override.then(|| {
            status_badge("Env override", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT)).into_any_element()
        });
        let show_discord_clear =
            !self.discord_client_id_input.is_empty() || !self.data.discord_client_id.is_empty();
        let discord_id_controls = row()
            .w_full()
            .flex_wrap()
            .gap(sp(10.))
            .child(
                div()
                    .id("set-discord-client-id")
                    .flex_1()
                    .min_w(sp(220.))
                    .h(sp(40.))
                    .px(sp(14.))
                    .rounded(sp(10.))
                    .bg(ca(SURFACE_HOVER))
                    .border_1()
                    .border_color(if discord_id_focused {
                        c(ACCENT)
                    } else {
                        ca(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .cursor_text()
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.active_input = ActiveInput::DiscordClientId;
                        s.dropdown = Dropdown::None;
                        cx.notify();
                    }))
                    .tip("Click to enter your Discord Application ID")
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(ca(if self.discord_client_id_input.is_empty() {
                                FG_TERTIARY
                            } else {
                                FG_PRIMARY
                            }))
                            .child(discord_id_display),
                    ),
            )
            .child(
                accent_pill_btn("save-discord-client-id", None, "Save", cx, |s, _| {
                    s.save_discord_client_id();
                })
                .h(sp(40.))
                .tip("Save Discord Application ID"),
            )
            .when(show_discord_clear, |d| {
                d.child(
                    surface_pill_btn(
                        "clear-discord-client-id",
                        Some(icons::CLOSE),
                        "Clear",
                        cx,
                        |s, _| s.clear_discord_client_id(),
                    )
                    .h(sp(40.))
                    .tip("Clear saved Discord Application ID"),
                )
            });

        let desktop_group = settings_group(
            "Desktop App",
            vec![
                settings_row(
                    "Discord Rich Presence",
                    Some(&discord_row_subtitle),
                    row().gap(sp(10.)).children(discord_status_pill).child(
                        toggle_switch(
                            "set-discord-rich-presence",
                            self.data.discord_rich_presence,
                            cx,
                            |s, _| s.toggle_discord_rich_presence(),
                        )
                        .tip(if self.data.discord_rich_presence {
                            "Disable Discord Rich Presence"
                        } else {
                            "Enable Discord Rich Presence"
                        }),
                    ),
                )
                .into_any_element(),
                settings_stacked_row(
                    "Discord Application ID",
                    Some(discord_id_subtitle),
                    false,
                    discord_env_badge,
                    discord_id_controls,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Playback & App",
                "Device-specific playback capabilities and desktop app behavior.",
            ))
            .child(hw_note)
            .child(playback_group)
            .child(desktop_group)
    }

    pub(super) fn render_settings_streaming(&self, cx: &Context<Self>) -> Div {
        let eng = &self.engine_stats;
        let (dot_color, status_text, status_color) = match self.server_online {
            Some(true) => (c(ACTION), "Online (Built-in Rust)", c(ACTION)),
            Some(false) => (c(DANGER), "Offline", c(DANGER)),
            None if self.engine_starting => (ca(FG_TERTIARY), "Starting…", ca(FG_SECONDARY)),
            None => (ca(FG_TERTIARY), "Standby (On Demand)", ca(FG_SECONDARY)),
        };

        let status_pill = row()
            .px(sp(12.))
            .py(sp(5.))
            .rounded_full()
            .bg(c(CARD_BG))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .gap(sp(8.))
            .whitespace_nowrap()
            .flex_shrink_0()
            .child(
                div()
                    .size(sp(8.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(dot_color),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(status_text),
            );

        let endpoint_label = if !eng.endpoint.is_empty() {
            eng.endpoint.clone()
        } else if self.server_online == Some(false) {
            "Local HTTP range server failed to start".to_owned()
        } else {
            "Starting local HTTP range server…".to_owned()
        };

        let cache_used_mb = eng.cache_bytes_used as f64 / (1024.0 * 1024.0);
        let cache_used_text = if cache_used_mb >= 1024.0 {
            format!("{:.2} GB", cache_used_mb / 1024.0)
        } else {
            format!("{cache_used_mb:.1} MB")
        };

        let can_clear_cache = self.engine.is_some() && self.playing.is_none();
        let clear_cache_btn = if can_clear_cache {
            surface_pill_btn(
                "streaming-clear-cache",
                Some(icons::CLOSE),
                "Clear Cache",
                cx,
                |s, _| s.clear_torrent_cache(),
            )
            .tip("Delete cached torrent files from disk")
        } else {
            disabled_pill(
                "streaming-clear-cache",
                Some(icons::CLOSE),
                "Clear Cache",
                DisabledPillStyle::SURFACE,
            )
            .tip("Stop playback and wait for engine to clear cache")
        };

        let stat_col = |label: &'static str, value: String| {
            column()
                .gap(sp(2.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(ca(FG_TERTIARY))
                        .child(label),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ca(FG_PRIMARY))
                        .child(value),
                )
        };

        let stats_strip = div()
            .w_full()
            .px(sp(18.))
            .py(sp(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(12.))
            .child(
                row()
                    .flex_wrap()
                    .gap(sp(18.))
                    .child(stat_col("ACTIVE TORRENTS", eng.active_torrents.to_string()))
                    .child(stat_col(
                        "PEERS",
                        format!("{} live ({} seeds)", eng.peers_live, eng.peers_seeders),
                    ))
                    .child(stat_col(
                        "TRANSFER",
                        format!(
                            "↓ {:.2} MB/s · ↑ {:.2} MB/s",
                            eng.download_mbps, eng.upload_mbps
                        ),
                    ))
                    .child(stat_col("DISK CACHE", cache_used_text)),
            )
            .child(clear_cache_btn);

        let mut server_rows: Vec<AnyElement> = vec![
            settings_row(
                &endpoint_label,
                Some("Standalone Rust BitTorrent + HTTP range server"),
                row().flex_wrap().gap(sp(10.)).child(status_pill).child(
                    surface_pill_btn(
                        "streaming-reload",
                        Some(icons::REFRESH),
                        "Reload",
                        cx,
                        |s, _| {
                            let was_starting = s.engine_starting;
                            let had_engine = s.engine.is_some();
                            s.check_server();
                            if was_starting {
                                s.show_toast("Built-in streaming engine is still starting…");
                            } else if had_engine {
                                s.show_toast("Checking streaming engine…");
                            } else {
                                s.show_toast("Restarting built-in streaming engine…");
                            }
                        },
                    )
                    .tip("Check or restart the built-in streaming engine"),
                ),
            )
            .into_any_element(),
        ];

        if let Some(err) = eng.error.as_deref().filter(|e| !e.trim().is_empty()) {
            server_rows.push(
                row()
                    .w_full()
                    .px(sp(18.))
                    .py(sp(12.))
                    .gap(sp(10.))
                    .bg(ca(DANGER_SOFT))
                    .child(icons::icon(icons::WARNING, 16., ch(DANGER)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(ca(FG_PRIMARY))
                            .child(err.to_owned()),
                    )
                    .into_any_element(),
            );
        }

        server_rows.push(stats_strip.into_any_element());
        let server_group = settings_group("Built-in Streaming Engine", server_rows);

        let cache_presets: [(Option<u32>, &str); 5] = [
            (Some(0), "No Caching"),
            (Some(2), "2 GB"),
            (Some(5), "5 GB"),
            (Some(10), "10 GB"),
            (None, "∞"),
        ];
        let mut cache_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, (val, label)) in cache_presets.into_iter().enumerate() {
            let tip = match val {
                Some(0) => "Disable local disk caching".to_owned(),
                Some(gb) => format!("Limit torrent disk cache to {gb} GB"),
                None => "Allow unlimited torrent disk cache".to_owned(),
            };
            cache_pills = cache_pills.child(
                settings_option_pill(
                    ("set-cache-size", idx),
                    label,
                    self.data.cache_size_gb == val,
                    false,
                    cx,
                    move |s, _| s.set_cache_size_gb(val),
                )
                .tip(tip),
            );
        }

        let mut profile_pills = div().w_full().flex().flex_wrap().gap(sp(6.));
        for (idx, prof) in TorrentProfile::ALL.into_iter().enumerate() {
            profile_pills = profile_pills.child(
                settings_option_pill(
                    ("set-torrent-profile", idx),
                    prof.label(),
                    self.data.torrent_profile == prof,
                    false,
                    cx,
                    move |s, _| s.set_torrent_profile(prof),
                )
                .tip(format!("Use {} torrent peer profile", prof.label())),
            );
        }

        let options_group = settings_group(
            "Server Options",
            vec![
                settings_stacked_row(
                    "Caching Size",
                    Some("Maximum local disk cache reserved for built-in torrent streams"),
                    false,
                    None,
                    cache_pills,
                )
                .into_any_element(),
                settings_stacked_row(
                    "Torrent Profile",
                    Some("Max concurrent peer connections for built-in P2P streaming"),
                    false,
                    None,
                    profile_pills,
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Streaming",
                "Lumenfin runs its own built-in Rust BitTorrent + HTTP range server for direct P2P playback.",
            ))
            .child(server_group)
            .child(options_group)
    }

    pub(super) fn render_settings_shortcuts(&self) -> Div {
        let general_group = settings_group(
            "General",
            SHORTCUTS_GENERAL
                .iter()
                .map(|(label, keys)| shortcut_row(label, keys))
                .collect(),
        );
        let player_group = settings_group(
            "Player",
            SHORTCUTS_PLAYER
                .iter()
                .map(|(label, keys)| shortcut_row(label, keys))
                .collect(),
        );
        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Shortcuts",
                "Keyboard controls for navigating Lumenfin and controlling video playback.",
            ))
            .child(general_group)
            .child(player_group)
    }

    pub(super) fn render_settings_help(&self, cx: &Context<Self>) -> Div {
        let version = env!("CARGO_PKG_VERSION");
        let server_state = match self.server_online {
            Some(true) => "Online (Built-in Rust)",
            Some(false) => "Offline",
            None if self.engine_starting => "Starting",
            None => "Standby (starts on demand)",
        };
        let endpoint = if self.engine_stats.endpoint.is_empty() {
            "127.0.0.1 (unbound)"
        } else {
            self.engine_stats.endpoint.as_str()
        };
        let details_payload = format!(
            "App: Lumenfin {version}\nRenderer: GPUI 0.3 + lumenfin-video / mpv\nNavigation: {:?}\nAdd-ons Installed: {}\nSaved Titles: {}\nStreaming Engine: {} ({})",
            self.data.nav_style,
            self.data.addons.len(),
            self.data.total_saved_titles_count(),
            endpoint,
            server_state,
        );

        let help_group = settings_group(
            "Help & Troubleshooting",
            vec![
                settings_row(
                    "Keyboard Shortcuts",
                    Some("View all navigation and video player hotkeys"),
                    surface_pill_btn(
                        "help-open-shortcuts",
                        Some(icons::KEYBOARD),
                        "View Shortcuts",
                        cx,
                        |s, _| {
                            s.screen.settings_section = SettingsSection::Shortcuts;
                            s.active_input = ActiveInput::None;
                        },
                    )
                    .tip("Open keyboard shortcuts reference"),
                )
                .into_any_element(),
                settings_row(
                    "Diagnostic Info",
                    Some("Copy app version, renderer, and streaming engine status to clipboard"),
                    surface_pill_btn(
                        "help-copy-details",
                        Some(icons::COPY),
                        "Copy Details",
                        cx,
                        move |s, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                details_payload.clone(),
                            ));
                            s.show_toast("App details copied to clipboard.");
                        },
                    )
                    .tip("Copy version and engine diagnostics to clipboard"),
                )
                .into_any_element(),
            ],
        );

        let about_group = settings_group(
            "About Lumenfin",
            vec![
                settings_row("App Version", None, caption(version)).into_any_element(),
                settings_row("Renderer", None, caption("GPUI 0.3 + lumenfin-video / mpv"))
                    .into_any_element(),
                settings_row(
                    "Add-on Compatibility",
                    Some("Lumenfin is an independent desktop media client supporting Add-on Protocol v3"),
                    caption("Protocol v3"),
                )
                .into_any_element(),
            ],
        );

        column()
            .w_full()
            .gap(sp(22.))
            .child(settings_page_header(
                "Help & About",
                "Diagnostics and application metadata.",
            ))
            .child(help_group)
            .child(about_group)
    }
}
