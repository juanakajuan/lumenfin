use super::widgets::{DisabledPillStyle, InlineSearchBox, disabled_pill, inline_search_box};
use crate::{
    ActiveInput, AddonDetailInfo, AddonsCatalog, ArtTier, CINEMA, Dropdown, Modal, Session,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};
use std::collections::HashSet;

const ADDON_TYPES: [(Option<&str>, &str); 6] = [
    (None, "All"),
    (Some("movie"), "Movie"),
    (Some("series"), "Series"),
    (Some("channel"), "Channel"),
    (Some("tv"), "TV"),
    (Some("other"), "Other"),
];

struct AddonCardData {
    name: String,
    version: Option<String>,
    description: String,
    logo: Option<String>,
    types: Vec<String>,
    resources: Vec<String>,
    manifest_url: String,
    configure_url: Option<String>,
    installed: bool,
    required: bool,
}

pub(super) fn format_addon_version(version: &str) -> Option<String> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        None
    } else {
        Some(format!("v{trimmed}"))
    }
}

fn format_type_name(ty: &str) -> String {
    if ty.eq_ignore_ascii_case("tv") {
        return "TV".to_owned();
    }
    let mut chars = ty.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn format_types_list(types: &[String]) -> String {
    if types.is_empty() {
        return "All".to_owned();
    }
    let mut formatted: Vec<String> = Vec::new();
    for ty in types {
        let label = format_type_name(ty);
        if !label.is_empty() && !formatted.contains(&label) {
            formatted.push(label);
        }
    }
    if formatted.is_empty() {
        "All".to_owned()
    } else {
        formatted.join(", ")
    }
}

pub(super) fn matches_addon_type(types: &[String], selected: Option<&str>) -> bool {
    let Some(target) = selected else {
        return true;
    };
    if types.is_empty() {
        return true;
    }
    if target.eq_ignore_ascii_case("other") {
        types.iter().any(|t| {
            t.eq_ignore_ascii_case("other")
                || !matches!(
                    t.to_ascii_lowercase().as_str(),
                    "movie" | "series" | "channel" | "tv"
                )
        })
    } else {
        types.iter().any(|t| t.eq_ignore_ascii_case(target))
    }
}

fn matches_addon_query(name: &str, description: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    name.to_lowercase().contains(query) || description.to_lowercase().contains(query)
}

fn render_addon_skeleton(idx: usize) -> Stateful<Div> {
    div()
        .id(("addon-skeleton", idx))
        .w_full()
        .p(sp(20.))
        .rounded(sp(14.))
        .bg(ca(SURFACE))
        .border_1()
        .border_color(ca(BORDER_SUBTLE))
        .flex()
        .items_center()
        .gap(sp(20.))
        .child(
            div()
                .size(sp(88.))
                .flex_shrink_0()
                .rounded(sp(12.))
                .overflow_hidden()
                .bg(c(CARD_BG)),
        )
        .child(
            column()
                .flex_1()
                .min_w_0()
                .gap(sp(10.))
                .child(
                    div()
                        .w(sp(220.))
                        .max_w_full()
                        .h(sp(20.))
                        .rounded(sp(6.))
                        .bg(ca(SURFACE_HOVER)),
                )
                .child(
                    div()
                        .w(sp(120.))
                        .h(sp(12.))
                        .rounded(sp(4.))
                        .bg(ca(SURFACE_HOVER)),
                )
                .child(
                    div()
                        .w(sp(420.))
                        .max_w_full()
                        .h(sp(14.))
                        .rounded(sp(4.))
                        .bg(ca(SURFACE_HOVER)),
                ),
        )
        .child(
            column()
                .w(sp(216.))
                .flex_shrink_0()
                .items_end()
                .gap(sp(8.))
                .child(
                    div()
                        .w(sp(168.))
                        .h(sp(40.))
                        .rounded_full()
                        .bg(ca(SURFACE_HOVER)),
                )
                .child(div().w(sp(120.)).h(sp(30.)).rounded_full().bg(ca(SURFACE))),
        )
}

impl Session {
    pub fn render_addons(&mut self, cx: &Context<Self>) -> Div {
        let catalog = self.screen.addons_catalog;
        let selected_type = self.screen.addons_type.clone();
        let filter_raw = self.screen.addons_filter.clone();
        let filter_query = filter_raw.trim().to_lowercase();
        let installing = self.installing;

        let top_bar =
            self.render_addons_toolbar(catalog, selected_type.as_deref(), &filter_raw, cx);

        let is_loading = catalog != AddonsCatalog::Installed && self.screen.pending > 0;
        let cards = self.collect_filtered_addons(catalog, selected_type.as_deref(), &filter_query);

        let mut list_inner = div().w_full().pb(sp(32.)).flex().flex_col().gap(sp(14.));
        if is_loading {
            for idx in 0..5usize {
                list_inner = list_inner.child(render_addon_skeleton(idx));
            }
        } else if cards.is_empty() {
            list_inner = list_inner.child(self.render_addons_empty(
                catalog,
                selected_type.as_deref(),
                &filter_query,
                cx,
            ));
        } else {
            for (idx, card) in cards.into_iter().enumerate() {
                list_inner = list_inner.child(self.render_addon_card(idx, card, installing, cx));
            }
        }

        let list = div()
            .id(("addons-list", self.generation))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.screen.page_scroll)
            .child(list_inner);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .px(sp(28.))
            .child(top_bar)
            .child(list)
    }

    fn render_addons_toolbar(
        &self,
        catalog: AddonsCatalog,
        selected_type: Option<&str>,
        filter_raw: &str,
        cx: &Context<Self>,
    ) -> Div {
        let type_label = ADDON_TYPES
            .iter()
            .find(|(val, _)| *val == selected_type)
            .map_or("All", |(_, label)| *label);
        let search_focused = self.active_input == ActiveInput::AddonsSearch;
        let catalog_open = self.dropdown == Dropdown::AddonsCatalog;
        let type_open = self.dropdown == Dropdown::AddonsType;

        let catalog_menu = catalog_open.then(|| {
            let mut panel = dropdown_scroll_panel("addons-catalog-menu", 180.)
                .flex()
                .flex_col()
                .gap(sp(2.));
            for (idx, item) in AddonsCatalog::ALL.into_iter().enumerate() {
                panel = panel.child(dropdown_option(
                    ("addons-cat-opt", idx),
                    item.label(),
                    catalog == item,
                    cx,
                    move |s, _| {
                        s.screen.addons_catalog = item;
                        match item {
                            AddonsCatalog::Installed => {
                                s.generation = s.generation.wrapping_add(1);
                                s.screen.pending = 0;
                            }
                            AddonsCatalog::Official => s.list_addons(false),
                            AddonsCatalog::Community => s.list_addons(true),
                        }
                    },
                ));
            }
            panel
        });

        let type_menu = type_open.then(|| {
            let mut panel = dropdown_scroll_panel("addons-type-menu", 160.)
                .flex()
                .flex_col()
                .gap(sp(2.));
            for (idx, (val, label)) in ADDON_TYPES.into_iter().enumerate() {
                panel = panel.child(dropdown_option(
                    ("addons-type-opt", idx),
                    label,
                    selected_type == val,
                    cx,
                    move |s, _| s.screen.addons_type = val.map(str::to_owned),
                ));
            }
            panel
        });

        let catalog_dropdown = div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_trigger(
                    "addons-catalog-trigger",
                    catalog.label(),
                    180.,
                    catalog_open,
                    Dropdown::AddonsCatalog,
                    cx,
                )
                .tip("Filter add-ons by catalog source"),
            )
            .when_some(catalog_menu, |d, menu| {
                d.child(deferred(menu).with_priority(1))
            });

        let type_dropdown = div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_trigger(
                    "addons-type-trigger",
                    type_label,
                    160.,
                    type_open,
                    Dropdown::AddonsType,
                    cx,
                )
                .tip("Filter add-ons by content type"),
            )
            .when_some(type_menu, |d, menu| {
                d.child(deferred(menu).with_priority(1))
            });

        let search_box = inline_search_box(
            InlineSearchBox {
                id: "addons-search-box",
                clear_id: "addons-search-clear",
                value: filter_raw,
                placeholder: "Search add-ons…",
                tip: "Search add-ons by name or description",
                clear_tip: "Clear add-on search",
                target: ActiveInput::AddonsSearch,
                focused: search_focused,
                on_clear: |s| s.screen.addons_filter.clear(),
            },
            cx,
        )
        .flex_1()
        .min_w(sp(160.))
        .max_w(sp(260.));

        div()
            .w_full()
            .py(sp(14.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(sp(12.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(sp(12.))
                    .child(catalog_dropdown)
                    .child(type_dropdown),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(sp(316.))
                    .max_w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(sp(12.))
                    .child(
                        action_pill_btn(
                            "addons-add-btn",
                            Some(icons::ADD),
                            "Add Add-on",
                            cx,
                            |s, _| {
                                s.addon_url_input.clear();
                                s.open_modal(Modal::AddAddon);
                            },
                        )
                        .h(sp(42.))
                        .tip("Install an add-on from a manifest URL"),
                    )
                    .child(search_box),
            )
    }

    fn collect_filtered_addons(
        &self,
        catalog: AddonsCatalog,
        selected_type: Option<&str>,
        filter_query: &str,
    ) -> Vec<AddonCardData> {
        if catalog == AddonsCatalog::Installed {
            self.data
                .addons
                .iter()
                .filter_map(|addon| {
                    let mut types = addon.types.clone();
                    if types.is_empty() {
                        for c in &addon.catalogs {
                            if !types.contains(&c.kind) {
                                types.push(c.kind.clone());
                            }
                        }
                        for r in &addon.resources {
                            for t in &r.types {
                                if !types.contains(t) {
                                    types.push(t.clone());
                                }
                            }
                        }
                    }
                    let description = addon.description.clone().unwrap_or_default();
                    if !matches_addon_type(&types, selected_type)
                        || !matches_addon_query(&addon.name, &description, filter_query)
                    {
                        return None;
                    }
                    let configure_url = if addon.configurable {
                        addon.url.join("configure").ok().map(|u| u.to_string())
                    } else {
                        None
                    };
                    let mut resources: Vec<String> = Vec::new();
                    for r in &addon.resources {
                        if !resources.contains(&r.name) {
                            resources.push(r.name.clone());
                        }
                    }
                    Some(AddonCardData {
                        name: addon.name.clone(),
                        version: addon.version.clone(),
                        description,
                        logo: addon.logo.clone(),
                        types,
                        resources,
                        manifest_url: addon.url.to_string(),
                        configure_url,
                        installed: true,
                        required: false,
                    })
                })
                .collect()
        } else {
            let installed_urls: HashSet<&url::Url> =
                self.data.addons.iter().map(|a| &a.url).collect();
            self.screen
                .listings
                .iter()
                .filter_map(|listing| {
                    if !matches_addon_type(&listing.types, selected_type)
                        || !matches_addon_query(&listing.name, &listing.description, filter_query)
                    {
                        return None;
                    }
                    let installed = installed_urls.contains(&listing.manifest);
                    Some(AddonCardData {
                        name: listing.name.clone(),
                        version: listing.version.clone(),
                        description: listing.description.clone(),
                        logo: listing.logo.clone(),
                        types: listing.types.clone(),
                        resources: vec![],
                        manifest_url: listing.manifest.to_string(),
                        configure_url: listing.configure.as_ref().map(ToString::to_string),
                        installed,
                        required: listing.required,
                    })
                })
                .collect()
        }
    }

    fn render_addons_empty(
        &self,
        catalog: AddonsCatalog,
        selected_type: Option<&str>,
        filter_query: &str,
        cx: &Context<Self>,
    ) -> Div {
        let has_filters = !filter_query.is_empty() || selected_type.is_some();
        let empty_title = if has_filters {
            "No add-ons match your current filters."
        } else if catalog == AddonsCatalog::Installed {
            "No add-ons installed yet."
        } else {
            "No add-ons loaded from this catalog."
        };
        let mut empty_card = column()
            .w_full()
            .py(sp(56.))
            .px(sp(24.))
            .rounded(sp(14.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .items_center()
            .justify_center()
            .gap(sp(12.))
            .child(icons::icon(icons::ADDONS_OUTLINE, 40., cha(FG_TERTIARY)))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(FG_PRIMARY))
                    .child(empty_title),
            );
        let mut empty_actions = row().flex_wrap().justify_center().gap(sp(10.));
        let mut has_actions = false;
        if has_filters {
            has_actions = true;
            empty_actions = empty_actions.child(
                surface_pill_btn(
                    "addons-clear-filters",
                    Some(icons::CLOSE),
                    "Clear Filters",
                    cx,
                    |s, _| {
                        s.screen.addons_filter.clear();
                        s.screen.addons_type = None;
                        s.active_input = ActiveInput::None;
                    },
                )
                .tip("Reset add-on search and type filter"),
            );
        }
        if catalog != AddonsCatalog::Installed && (!has_filters || self.screen.listings.is_empty())
        {
            has_actions = true;
            let is_community = catalog == AddonsCatalog::Community;
            empty_actions = empty_actions.child(
                surface_pill_btn(
                    "addons-reload-catalog",
                    Some(icons::REFRESH),
                    "Reload Catalog",
                    cx,
                    move |s, _| s.list_addons(is_community),
                )
                .tip("Reload add-on directory from server"),
            );
        }
        if has_actions {
            empty_card = empty_card.child(empty_actions);
        }
        empty_card
    }

    fn render_addon_card(
        &mut self,
        idx: usize,
        card: AddonCardData,
        installing: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let detail_info = AddonDetailInfo {
            name: card.name.clone(),
            version: card.version.clone(),
            description: card.description.clone(),
            logo: card.logo.clone(),
            types: card.types.clone(),
            resources: card.resources.clone(),
            manifest_url: card.manifest_url.clone(),
            configure_url: card.configure_url.clone(),
            installed: card.installed,
            required: card.required,
        };
        let loaded_logo = card.logo.as_ref().and_then(|url| {
            self.request_art(url, ArtTier::Avatar);
            self.loaded_art(url, ArtTier::Avatar).cloned()
        });
        let logo_inner = if let Some(image) = loaded_logo {
            div().size_full().rounded(sp(12.)).overflow_hidden().child(
                img(image)
                    .size_full()
                    .rounded(sp(12.))
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::ADDONS, 36., cha(FG_SECONDARY)))
        };
        let logo_node = div()
            .size(sp(88.))
            .flex_shrink_0()
            .rounded(sp(12.))
            .bg(c(CARD_BG))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(logo_inner);

        let types_str = format_types_list(&card.types);
        let desc_text = if card.description.is_empty() {
            "No description provided.".to_owned()
        } else {
            card.description.clone()
        };
        let version_label = card.version.as_deref().and_then(format_addon_version);

        let center_info = column()
            .flex_1()
            .min_w_0()
            .gap(sp(6.))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(sp(10.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ca(FG_PRIMARY))
                            .child(card.name.clone()),
                    )
                    .when_some(version_label, |d, v| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(ca(FG_TERTIARY))
                                .child(v),
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(ca(FG_TERTIARY))
                    .child(types_str),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_sm()
                    .text_color(ca(FG_SECONDARY))
                    .line_clamp(2)
                    .child(desc_text),
            );

        let is_core = card.manifest_url == CINEMA;
        let mut top_actions = div()
            .w_full()
            .flex()
            .items_center()
            .justify_end()
            .gap(sp(8.));
        if card.installed {
            if let Some(cfg_url) = card.configure_url.clone() {
                top_actions = top_actions.child(
                    circle_icon_btn(
                        ("addon-cfg", idx),
                        CircleIconButton {
                            diameter: 40.,
                            icon: icons::SETTINGS_OUTLINE,
                            icon_size: 16.,
                            active: false,
                            tooltip: format!("Configure {} in browser", card.name).into(),
                        },
                        cx,
                        move |_, cx| cx.open_url(&cfg_url),
                    )
                    .flex_shrink_0(),
                );
            }
            let refresh_url = card.manifest_url.clone();
            let refresh_btn = if installing {
                div()
                    .id(("addon-refresh", idx))
                    .size(sp(40.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(ca(SURFACE))
                    .border_1()
                    .border_color(ca(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_default()
                    .child(icons::icon(icons::REFRESH, 16., cha(FG_MUTED)))
                    .tip("Installing another add-on…")
            } else {
                circle_icon_btn(
                    ("addon-refresh", idx),
                    CircleIconButton {
                        diameter: 40.,
                        icon: icons::REFRESH,
                        icon_size: 16.,
                        active: false,
                        tooltip: format!("Refresh {} manifest", card.name).into(),
                    },
                    cx,
                    move |s, _| s.install(refresh_url.clone(), false),
                )
                .flex_shrink_0()
            };
            top_actions = top_actions.child(refresh_btn);
            if is_core {
                top_actions = top_actions.child(
                    div()
                        .w(sp(120.))
                        .h(sp(40.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(status_badge("Core", ACCENT_SOFT, ACCENT_BORDER, ch(ACCENT))),
                );
            } else {
                let remove_url = card.manifest_url.clone();
                top_actions = top_actions.child(
                    danger_pill_btn(
                        ("addon-uninstall", idx),
                        None,
                        "Uninstall",
                        cx,
                        move |s, _| s.uninstall_addon(&remove_url),
                    )
                    .w(sp(120.))
                    .tip(format!("Uninstall {}", card.name)),
                );
            }
        } else {
            if let Some(cfg_url) = card.configure_url.clone() {
                if card.required {
                    top_actions = top_actions.child(
                        accent_pill_btn(
                            ("addon-cfg-req", idx),
                            Some(icons::SETTINGS_OUTLINE),
                            "Configure",
                            cx,
                            move |_, cx| cx.open_url(&cfg_url),
                        )
                        .h(sp(40.))
                        .w_full()
                        .tip(format!(
                            "Configure {} in browser before installing",
                            card.name
                        )),
                    );
                } else {
                    top_actions = top_actions.child(
                        circle_icon_btn(
                            ("addon-dir-cfg", idx),
                            CircleIconButton {
                                diameter: 40.,
                                icon: icons::SETTINGS_OUTLINE,
                                icon_size: 16.,
                                active: false,
                                tooltip: format!("Configure {} in browser", card.name).into(),
                            },
                            cx,
                            move |_, cx| cx.open_url(&cfg_url),
                        )
                        .flex_shrink_0(),
                    );
                }
            }
            if !card.required {
                let install_url = card.manifest_url.clone();
                let install_btn = if installing {
                    disabled_pill(
                        ("addon-install", idx),
                        None,
                        "Install",
                        DisabledPillStyle::tinted(ACTION_SOFT, ACTION_BORDER),
                    )
                    .w(sp(120.))
                    .tip("Installing another add-on…")
                } else {
                    action_pill_btn(("addon-install", idx), None, "Install", cx, move |s, _| {
                        s.install(install_url.clone(), false)
                    })
                    .h(sp(40.))
                    .w(sp(120.))
                    .tip(format!("Install {}", card.name))
                };
                top_actions = top_actions.child(install_btn);
            }
        }

        let share_title = card.name.clone();
        let share_url = card.manifest_url.clone();
        let share_btn = div()
            .id(("addon-share", idx))
            .h(sp(32.))
            .px(sp(12.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(sp(6.))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(ca(FG_SECONDARY))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)).text_color(ca(FG_PRIMARY)))
            .child(icons::icon(icons::SHARE, 14., cha(FG_SECONDARY)))
            .child("Share Add-on")
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_modal(Modal::Share {
                    title: share_title.clone(),
                    url: share_url.clone(),
                });
                cx.notify();
            }))
            .tip(format!("Share {} manifest link", card.name));

        let right_actions = div()
            .id(("addon-actions", idx))
            .w(sp(216.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_end()
            .gap(sp(8.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(top_actions)
            .child(share_btn);

        div()
            .id(("addon-card", idx))
            .w_full()
            .p(sp(20.))
            .rounded(sp(14.))
            .bg(ca(SURFACE))
            .border_1()
            .border_color(ca(BORDER_SUBTLE))
            .flex()
            .items_center()
            .gap(sp(20.))
            .cursor_pointer()
            .hover(|s| s.bg(ca(SURFACE_HOVER)))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.open_modal(Modal::AddonDetails(detail_info.clone()));
                cx.notify();
            }))
            .tip(format!("View details for {}", card.name))
            .child(logo_node)
            .child(center_info)
            .child(right_actions)
    }
}
