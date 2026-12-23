use crate::{
    ActiveInput, Page, Session,
    downloads::{DownloadItem, DownloadKind, DownloadStatus, DownloadsFilter, format_bytes},
    i18n::{TextKey, tr},
    store::display_path_with_tilde,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn format_download_size(item: &DownloadItem) -> String {
    match item.total_bytes {
        Some(total) if total > 0 => {
            let pct = ((item.bytes_downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
            format!(
                "{} / {} ({:.0}%)",
                format_bytes(item.bytes_downloaded),
                format_bytes(total),
                pct
            )
        }
        _ if item.bytes_downloaded > 0 => format_bytes(item.bytes_downloaded),
        _ => "Starting…".to_owned(),
    }
}

impl Session {
    pub fn render_downloads(&self, cx: &Context<Self>) -> Div {
        let current_filter = self.screen.downloads_filter;
        let query = self.screen.downloads_search.clone();
        let header = self.render_downloads_header(current_filter, &query, cx);

        let filtered: Vec<_> = self
            .data
            .downloads
            .iter()
            .filter(|item| current_filter.matches(item) && item.matches_query(&query))
            .cloned()
            .collect();

        let body: AnyElement = if filtered.is_empty() {
            self.render_downloads_empty(cx).into_any_element()
        } else {
            let mut list = div()
                .id("downloads-list")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(sp(10.));

            for (idx, item) in filtered.into_iter().enumerate() {
                list = list.child(self.render_download_card(idx, item, cx));
            }
            list.into_any_element()
        };

        div()
            .size_full()
            .px(sp(28.))
            .pb(sp(32.))
            .flex()
            .flex_col()
            .gap(sp(16.))
            .child(header)
            .child(body)
    }

    fn render_downloads_header(
        &self,
        current_filter: DownloadsFilter,
        query: &str,
        cx: &Context<Self>,
    ) -> Div {
        let search_focused = self.active_input == ActiveInput::DownloadsSearch;

        let mut chips = row().flex_wrap().gap(sp(6.));
        for (idx, filter) in DownloadsFilter::ALL.into_iter().enumerate() {
            let active = filter == current_filter;
            let count = self
                .data
                .downloads
                .iter()
                .filter(|item| filter.matches(item))
                .count();
            let base_label = match filter {
                DownloadsFilter::All => tr(TextKey::DownloadsAll),
                DownloadsFilter::InProgress => tr(TextKey::DownloadsInProgress),
                DownloadsFilter::Completed => tr(TextKey::DownloadsCompleted),
            };
            let label = if count > 0 {
                format!("{base_label} ({count})")
            } else {
                base_label.to_owned()
            };
            chips = chips.child(
                div()
                    .id(("downloads-filter", idx))
                    .h(sp(38.))
                    .px(sp(16.))
                    .rounded_full()
                    .bg(if active { c(ACCENT) } else { ca(SURFACE) })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { ca(BORDER_SUBTLE) })
                    .flex()
                    .items_center()
                    .text_sm()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        ca(FG_PRIMARY)
                    } else {
                        ca(FG_SECONDARY)
                    })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s.bg(c(ACCENT_HOVER))
                        } else {
                            s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY))
                        }
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.screen.downloads_filter = filter;
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let search_box = div()
            .id("downloads-search-input")
            .w(sp(280.))
            .h(sp(40.))
            .px(sp(14.))
            .rounded_full()
            .bg(ca(SURFACE))
            .border_1()
            .border_color(if search_focused {
                ca(BORDER_ACTIVE)
            } else {
                ca(BORDER_SUBTLE)
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(8.))
            .cursor_text()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(|s, _, _, cx| {
                cx.stop_propagation();
                s.active_input = ActiveInput::DownloadsSearch;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(if query.is_empty() {
                        ca(FG_TERTIARY)
                    } else {
                        ca(FG_PRIMARY)
                    })
                    .child(if query.is_empty() {
                        tr(TextKey::DownloadsSearchPlaceholder).to_owned()
                    } else if search_focused {
                        format!("{query}|")
                    } else {
                        query.to_owned()
                    }),
            )
            .child(if !query.is_empty() {
                div()
                    .id("downloads-search-clear")
                    .size(sp(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(ca(SURFACE_STRONG)))
                    .child(icons::icon(icons::CLOSE, 12., cha(FG_SECONDARY)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.screen.downloads_search.clear();
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                icons::icon(icons::SEARCH, 16., cha(FG_TERTIARY)).into_any_element()
            })
            .tip(tr(TextKey::DownloadsSearchPlaceholder));

        div()
            .w_full()
            .py(sp(12.))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(14.))
            .child(chips)
            .child(search_box)
    }

    fn render_downloads_empty(&self, cx: &Context<Self>) -> Div {
        let empty_title = if self.data.downloads.is_empty() {
            "No downloads yet"
        } else {
            "No matching downloads"
        };
        let empty_detail = if self.data.downloads.is_empty() {
            "Use Options → Download Video or Download Subtitles during playback to save files to Downloads/Lumenfin."
        } else {
            "Try switching the filter or clearing your search query."
        };
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                column()
                    .max_w(sp(540.))
                    .w_full()
                    .p(sp(32.))
                    .rounded(sp(20.))
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .items_center()
                    .gap(sp(16.))
                    .child(
                        div()
                            .size(sp(72.))
                            .rounded_full()
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::DOWNLOAD, 38., cha(FG_SECONDARY))),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(empty_title),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(ca(FG_SECONDARY))
                            .text_center()
                            .child(empty_detail),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .justify_center()
                            .gap(sp(12.))
                            .child(
                                accent_pill_btn(
                                    "downloads-add-local",
                                    Some(icons::ADD),
                                    tr(TextKey::DownloadsAddLocal),
                                    cx,
                                    |s, cx| s.open_files(cx),
                                )
                                .tip("Import local video files into Watchlist"),
                            )
                            .child(
                                surface_pill_btn(
                                    "downloads-go-library",
                                    Some(icons::BOOKMARK_OUTLINE),
                                    tr(TextKey::DownloadsOpenLibrary),
                                    cx,
                                    |s, _| s.navigate(Page::Library),
                                )
                                .h(sp(44.))
                                .tip("Open Watchlist"),
                            ),
                    ),
            )
    }

    fn render_download_card(
        &self,
        idx: usize,
        item: DownloadItem,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id_play = item.id.clone();
        let id_folder = item.id.clone();
        let id_cancel = item.id.clone();
        let id_retry = item.id.clone();
        let id_remove = item.id.clone();
        let id_delete = item.id.clone();
        let is_video = item.kind == DownloadKind::Video;
        let progress = item.progress_fraction();
        let size_text = format_download_size(&item);

        let (status_badge_el, err_line) = match &item.status {
            DownloadStatus::InProgress => (
                status_badge("Downloading", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT)),
                None,
            ),
            DownloadStatus::Completed => (
                status_badge("Completed", ACTION_SOFT, ACTION_BORDER, ch(ACTION)),
                None,
            ),
            DownloadStatus::Cancelled => (
                status_badge("Cancelled", WARNING_SOFT, WARNING_BORDER, ch(WARNING)),
                None,
            ),
            DownloadStatus::Failed(err) => (
                status_badge("Failed", DANGER_SOFT, DANGER_BORDER, ch(DANGER)),
                Some(err.clone()),
            ),
        };

        let mut actions = row().flex_shrink_0().gap(sp(6.));
        match &item.status {
            DownloadStatus::InProgress => {
                actions = actions.child(
                    surface_pill_btn(
                        ("dl-cancel", idx),
                        Some(icons::CLOSE),
                        "Cancel",
                        cx,
                        move |s, _| s.cancel_download(&id_cancel),
                    )
                    .h(sp(34.)),
                );
            }
            DownloadStatus::Completed => {
                if is_video {
                    actions = actions.child(
                        accent_pill_btn(
                            ("dl-play", idx),
                            Some(icons::PLAY),
                            "Play",
                            cx,
                            move |s, _| s.play_downloaded_item(&id_play),
                        )
                        .h(sp(34.)),
                    );
                }
                actions = actions
                    .child(
                        surface_pill_btn(
                            ("dl-folder", idx),
                            Some(icons::EXTERNAL_LINK),
                            "Folder",
                            cx,
                            move |s, _| s.reveal_download(&id_folder),
                        )
                        .h(sp(34.)),
                    )
                    .child(
                        surface_pill_btn(
                            ("dl-delete", idx),
                            Some(icons::CLOSE),
                            "Delete",
                            cx,
                            move |s, _| s.remove_download(&id_delete, true),
                        )
                        .h(sp(34.))
                        .tip("Delete file from disk and remove entry"),
                    );
            }
            DownloadStatus::Failed(_) | DownloadStatus::Cancelled => {
                actions = actions
                    .child(
                        accent_pill_btn(
                            ("dl-retry", idx),
                            Some(icons::REFRESH),
                            "Retry",
                            cx,
                            move |s, _| s.retry_download(&id_retry),
                        )
                        .h(sp(34.)),
                    )
                    .child(
                        surface_pill_btn(
                            ("dl-remove", idx),
                            Some(icons::CLOSE),
                            "Remove",
                            cx,
                            move |s, _| s.remove_download(&id_remove, false),
                        )
                        .h(sp(34.)),
                    );
            }
        }

        div()
            .id(("download-card", idx))
            .w_full()
            .p(sp(16.))
            .rounded(sp(14.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_between()
            .gap(sp(16.))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(sp(14.))
                    .child(
                        div()
                            .size(sp(48.))
                            .flex_shrink_0()
                            .rounded(sp(10.))
                            .bg(ca(SURFACE_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(
                                if is_video {
                                    icons::PLAY
                                } else {
                                    icons::SUBTITLES
                                },
                                22.,
                                ch(ACCENT),
                            )),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(5.))
                            .child(
                                row()
                                    .gap(sp(8.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(ca(FG_PRIMARY))
                                            .truncate()
                                            .child(item.title),
                                    )
                                    .child(status_badge(
                                        item.kind.label(),
                                        SURFACE_HOVER,
                                        BORDER_SUBTLE,
                                        cha(FG_SECONDARY),
                                    ))
                                    .child(status_badge_el),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(ca(FG_SECONDARY))
                                    .truncate()
                                    .child(format!(
                                        "{size_text} · {}",
                                        display_path_with_tilde(&item.file_path)
                                    )),
                            )
                            .when_some(err_line, |d, err| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(c(DANGER))
                                        .truncate()
                                        .child(err),
                                )
                            })
                            .when(matches!(item.status, DownloadStatus::InProgress), |d| {
                                let pct = progress.unwrap_or(0.15);
                                d.child(
                                    div()
                                        .w_full()
                                        .max_w(sp(360.))
                                        .h(sp(4.))
                                        .rounded_full()
                                        .bg(ca(PROGRESS_TRACK))
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(pct)).bg(c(ACCENT))),
                                )
                            }),
                    ),
            )
            .child(actions)
    }
}
