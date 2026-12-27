use crate::{
    ActiveInput, Page, Session,
    downloads::{DownloadItem, DownloadKind, DownloadStatus, DownloadsFilter, format_bytes},
    i18n::{TextKey, tr},
    store::display_path_with_tilde,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

fn format_download_size(item: &DownloadItem) -> String {
    if item.status == DownloadStatus::Completed {
        return format_bytes(item.total_bytes.unwrap_or(item.bytes_downloaded));
    }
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
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(self.smooth_scroll.tracked(&self.screen.page_scroll))
                .flex()
                .flex_col()
                .pb(sp(32.));

            for (idx, item) in filtered.into_iter().enumerate() {
                list = list.child(self.render_download_card(idx, item, cx));
            }
            list.into_any_element()
        };

        div()
            .size_full()
            .px(sp(28.))
            .flex()
            .flex_col()
            .child(header)
            .child(body)
    }

    fn render_downloads_header(
        &self,
        current_filter: DownloadsFilter,
        query: &str,
        cx: &Context<Self>,
    ) -> Div {
        let header = div()
            .w_full()
            .pt(sp(12.))
            .pb(sp(16.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(sp(10.))
            .child(page_title(tr(TextKey::NavDownloads)).pr(sp(12.)));
        if self.data.downloads.is_empty() {
            return header;
        }
        let chips = row().flex_wrap().gap(sp(4.)).children(
            DownloadsFilter::ALL
                .into_iter()
                .enumerate()
                .map(|(idx, filter)| {
                    let count = self
                        .data
                        .downloads
                        .iter()
                        .filter(|item| filter.matches(item))
                        .count();
                    let label = match filter {
                        DownloadsFilter::All => tr(TextKey::DownloadsAll),
                        DownloadsFilter::InProgress => tr(TextKey::DownloadsInProgress),
                        DownloadsFilter::Completed => tr(TextKey::DownloadsCompleted),
                    };
                    filter_chip(
                        ("downloads-filter", idx),
                        label,
                        Some(count),
                        filter == current_filter,
                        cx,
                        move |s, _| s.screen.downloads_filter = filter,
                    )
                }),
        );
        let search_box = inline_search_box(
            InlineSearchBox {
                id: "downloads-search-input",
                clear_id: "downloads-search-clear",
                value: query,
                placeholder: tr(TextKey::DownloadsSearchPlaceholder),
                tip: tr(TextKey::DownloadsSearchPlaceholder),
                clear_tip: "Clear search",
                target: ActiveInput::DownloadsSearch,
                focused: self.active_input == ActiveInput::DownloadsSearch,
                on_clear: |s| s.screen.downloads_search.clear(),
            },
            cx,
        )
        .h(sp(40.))
        .w(sp(240.));
        header.child(chips).child(div().flex_1()).child(search_box)
    }

    fn render_downloads_empty(&self, cx: &Context<Self>) -> Div {
        if !self.data.downloads.is_empty() {
            return empty_state(
                "No matching downloads",
                "Try another filter or clear your search.",
                [
                    surface_pill_btn("downloads-show-all", None, "Show all", cx, |s, _| {
                        s.screen.downloads_filter = DownloadsFilter::All;
                        s.screen.downloads_search.clear();
                    })
                    .into_any_element(),
                ],
            );
        }
        empty_state(
            "No downloads yet",
            "While a video plays, open Options and choose Download Video or Download Subtitles.",
            [
                accent_pill_btn(
                    "downloads-add-local",
                    None,
                    tr(TextKey::DownloadsAddLocal),
                    cx,
                    |s, cx| s.open_files(cx),
                )
                .into_any_element(),
                surface_pill_btn(
                    "downloads-go-library",
                    None,
                    tr(TextKey::DownloadsOpenLibrary),
                    cx,
                    |s, _| s.navigate(Page::Library),
                )
                .h(sp(44.))
                .into_any_element(),
            ],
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

        let (status_text, err_line) = match &item.status {
            DownloadStatus::InProgress => (Some("Downloading"), None),
            DownloadStatus::Completed => (None, None),
            DownloadStatus::Cancelled => (Some("Cancelled"), None),
            DownloadStatus::Failed(err) => (None, Some(format!("Failed: {err}"))),
        };
        let facts = [
            Some(item.kind.label().to_owned()),
            status_text.map(str::to_owned),
            Some(size_text),
            Some(display_path_with_tilde(&item.file_path)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

        let mut actions = row().flex_shrink_0().gap(sp(6.));
        match &item.status {
            DownloadStatus::InProgress => {
                actions = actions.child(
                    surface_pill_btn(("dl-cancel", idx), None, "Cancel", cx, move |s, _| {
                        s.cancel_download(&id_cancel)
                    })
                    .h(sp(34.)),
                );
            }
            DownloadStatus::Completed => {
                if is_video {
                    actions = actions.child(
                        surface_pill_btn(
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
                            None,
                            "Show in folder",
                            cx,
                            move |s, _| s.reveal_download(&id_folder),
                        )
                        .h(sp(34.)),
                    )
                    .child(
                        surface_pill_btn(("dl-delete", idx), None, "Delete", cx, move |s, _| {
                            s.remove_download(&id_delete, true)
                        })
                        .h(sp(34.))
                        .tip("Delete file from disk and remove entry"),
                    );
            }
            DownloadStatus::Failed(_) | DownloadStatus::Cancelled => {
                actions = actions
                    .child(
                        surface_pill_btn(
                            ("dl-retry", idx),
                            Some(icons::REFRESH),
                            "Retry",
                            cx,
                            move |s, _| s.retry_download(&id_retry),
                        )
                        .h(sp(34.)),
                    )
                    .child(
                        surface_pill_btn(("dl-remove", idx), None, "Remove", cx, move |s, _| {
                            s.remove_download(&id_remove, false)
                        })
                        .h(sp(34.)),
                    );
            }
        }

        div()
            .id(("download-card", idx))
            .w_full()
            .py(sp(14.))
            .border_t_1()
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
                                cha(FG_SECONDARY),
                            )),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(sp(5.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ca(FG_PRIMARY))
                                    .truncate()
                                    .child(item.title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(ca(FG_SECONDARY))
                                    .truncate()
                                    .child(facts),
                            )
                            .when_some(err_line, |d, err| {
                                d.child(div().text_xs().text_color(c(DANGER)).truncate().child(err))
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
