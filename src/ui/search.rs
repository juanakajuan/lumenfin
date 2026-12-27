use super::{components::row, icons, theme::*};
use crate::{
    ActiveInput, Dropdown, Message, Page, SearchAction, Session,
    addon::{Catalog, Meta},
    classify_search_input,
};
use gpui::{prelude::*, *};
use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};
use unicode_segmentation::UnicodeSegmentation;

const MAX_TITLES: usize = 6;

#[derive(Default)]
pub(crate) struct SearchState {
    anchor: usize,
    caret: usize,
    highlighted: Option<usize>,
    revision: u64,
    debounce: Option<Task<()>>,
    titles: Option<Vec<Meta>>,
    pending: usize,
}

impl SearchState {
    pub(crate) fn reset(&mut self, caret: usize) {
        *self = Self {
            anchor: caret,
            caret,
            revision: self.revision.wrapping_add(1),
            ..Default::default()
        };
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn move_to(&mut self, offset: usize, extend: bool) {
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
    }

    fn replace(&mut self, text: &mut String, value: &str) {
        let range = self.selection();
        let end = range.start + value.len();
        text.replace_range(range, value);
        self.reset(end);
    }
}

fn adjacent(text: &str, caret: usize, forward: bool, word: bool) -> usize {
    if forward {
        let right = &text[caret..];
        if word {
            right
                .unicode_word_indices()
                .next()
                .map_or(text.len(), |(i, w)| caret + i + w.len())
        } else {
            right
                .graphemes(true)
                .next()
                .map_or(text.len(), |g| caret + g.len())
        }
    } else {
        let left = &text[..caret];
        if word {
            left.unicode_word_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        } else {
            left.grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }
}

fn rank(query: &str, name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    if query == name {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    if name.contains(query) {
        return Some(2);
    }
    let mut chars = name.chars();
    for target in query.chars().filter(|c| !c.is_whitespace()) {
        chars.find(|&c| c == target)?;
    }
    Some(3)
}

fn best_matches<'a>(
    query: &str,
    candidates: impl Iterator<Item = &'a Meta>,
    remote: bool,
) -> Vec<Meta> {
    let query = query.to_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut positions = std::collections::HashMap::new();
    let mut ranked: Vec<_> = candidates
        .filter(|m| seen.insert((&m.kind, &m.id)))
        .filter_map(|m| {
            let score = rank(&query, &m.name).or(remote.then_some(4))?;
            let position = positions.entry((score, &m.kind)).or_insert(0usize);
            *position += 1;
            Some(((score, *position), m))
        })
        .collect();
    ranked.sort_by_key(|(score, _)| *score);
    ranked
        .into_iter()
        .take(MAX_TITLES)
        .map(|(_, m)| m.clone())
        .collect()
}

impl Session {
    pub(crate) fn search_catalogs(&self) -> impl Iterator<Item = (usize, &Catalog)> {
        self.catalogs()
            .filter(|(_, c)| c.search && c.required.iter().all(|r| r == "search"))
    }

    pub(crate) fn remember_search(&mut self, query: &str) {
        self.data.search_history.retain(|q| q != query);
        self.data.search_history.insert(0, query.to_owned());
        self.data.search_history.truncate(12);
        self.save();
    }

    pub(crate) fn show_search_history(&mut self) {
        let state = &mut self.search_state;
        state.highlighted = None;
        state.titles = None;
        state.debounce = None;
        state.revision = state.revision.wrapping_add(1);
        self.dropdown = if self.data.search_history.is_empty() {
            Dropdown::None
        } else {
            Dropdown::SearchDropdown
        };
    }

    pub(super) fn clear_search(&mut self) {
        self.input.clear();
        self.search_state.reset(0);
        if self.screen.page == Page::Search {
            self.screen.query.clear();
            self.screen.shelves.clear();
        }
        self.open_search();
    }

    pub(super) fn edit_search(&mut self, value: &str, cx: &mut Context<Self>) {
        let previous = self.search_state.titles.take().unwrap_or_default();
        self.search_state.replace(&mut self.input, value);
        let query = self.input.trim();
        if query.is_empty() {
            self.show_search_history();
            return;
        }
        if classify_search_input(query) != SearchAction::SearchQuery || query.contains("://") {
            self.dropdown = Dropdown::None;
            return;
        }
        self.dropdown = Dropdown::SearchDropdown;
        let candidates = self.data.all_saved_metas().chain(
            std::iter::once(&self.screen)
                .chain(self.nav_history.back_screens().iter().rev())
                .flat_map(|screen| &screen.shelves)
                .flat_map(|s| &s.items),
        );
        self.search_state.titles = Some(best_matches(
            query,
            previous.iter().chain(candidates),
            false,
        ));
        if query.chars().count() >= 2 {
            self.search_state.pending = 1;
            let revision = self.search_state.revision;
            self.search_state.debounce = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.dropdown != Dropdown::SearchDropdown || s.search_state.revision != revision
                    {
                        return;
                    }
                    let mut count = 0;
                    for (index, catalog) in s.search_catalogs() {
                        let addon = s.data.addons[index].clone();
                        let catalog = catalog.clone();
                        let query = s.input.trim().to_owned();
                        s.task(move || {
                            Message::Suggestions(
                                revision,
                                addon.catalog(&catalog, &query, "", 0).unwrap_or_default(),
                            )
                        });
                        count += 1;
                    }
                    s.search_state.pending = count;
                    cx.notify();
                });
            }));
        }
        self.request_search_posters();
    }

    fn request_search_posters(&mut self) {
        let posters: Vec<_> = self
            .search_state
            .titles
            .iter()
            .flatten()
            .filter_map(|m| m.poster.clone())
            .collect();
        for poster in posters {
            self.request_art_in(&poster, crate::ArtBucket::Poster);
        }
    }

    pub(crate) fn receive_suggestions(&mut self, revision: u64, items: Vec<Meta>) {
        let state = &mut self.search_state;
        if state.revision != revision || self.dropdown != Dropdown::SearchDropdown {
            return;
        }
        if let Some(titles) = &mut state.titles {
            state.pending = state.pending.saturating_sub(1);
            let selected = state.highlighted.and_then(|i| titles.get(i));
            let new = best_matches(self.input.trim(), titles.iter().chain(&items), true);
            if let Some(selected) = selected {
                state.highlighted = new
                    .iter()
                    .position(|m| m.kind == selected.kind && m.id == selected.id);
            }
            *titles = new;
            self.request_search_posters();
        }
    }

    fn choose_search_title(&mut self, meta: Meta) {
        self.remember_search(&meta.name);
        self.details(meta);
    }

    pub(super) fn search_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        let state = &mut self.search_state;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        let range = state.selection();
        let key = k.key.as_str();
        match key {
            "a" if ctrl => {
                state.anchor = 0;
                state.caret = self.input.len();
            }
            "c" | "x" if ctrl && !range.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.input[range].to_owned()));
                if key == "x" {
                    self.edit_search("", cx);
                }
            }
            "home" => state.move_to(0, shift),
            "end" => state.move_to(self.input.len(), shift),
            "left" | "right" => {
                let forward = key == "right";
                let offset = if !shift && !range.is_empty() {
                    if forward { range.end } else { range.start }
                } else {
                    adjacent(&self.input, state.caret, forward, ctrl)
                };
                state.move_to(offset, shift);
            }
            "backspace" | "delete" => {
                if range.is_empty() {
                    state.anchor = adjacent(&self.input, state.caret, key == "delete", ctrl);
                }
                if state.anchor != state.caret {
                    self.edit_search("", cx);
                }
            }
            "down" | "up" => {
                let count = state
                    .titles
                    .as_ref()
                    .map_or_else(|| self.data.search_history.len(), Vec::len);
                if count > 0 {
                    if self.dropdown != Dropdown::SearchDropdown {
                        state.highlighted = None;
                    }
                    self.dropdown = Dropdown::SearchDropdown;
                    state.highlighted = match (key, state.highlighted) {
                        ("down", Some(i)) => (i + 1 < count).then_some(i + 1),
                        ("down", None) => Some(0),
                        (_, Some(i)) => i.checked_sub(1),
                        (_, None) => Some(count - 1),
                    };
                }
            }
            "enter" => {
                if self.dropdown == Dropdown::SearchDropdown
                    && let Some(i) = state.highlighted
                {
                    if let Some(titles) = &state.titles {
                        if let Some(m) = titles.get(i).cloned() {
                            self.choose_search_title(m);
                        }
                    } else if let Some(q) = self.data.search_history.get(i) {
                        self.input = q.clone();
                        self.search();
                    }
                } else {
                    self.submit_search();
                }
            }
            "space" if !ctrl => self.edit_search(" ", cx),
            _ if !ctrl && !k.modifiers.alt => {
                if let Some(t) = &k.key_char
                    && !t.chars().any(char::is_control)
                {
                    self.edit_search(t, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn render_search_text(&self, cx: &Context<Self>) -> Stateful<Div> {
        let focused = self.active_input == ActiveInput::Search;
        let empty = self.input.is_empty();
        let text: SharedString = if empty {
            "Search or paste link".into()
        } else {
            self.input.clone().into()
        };
        let selection = self.search_state.selection();
        let caret = self.search_state.caret;
        let layout = Rc::new(RefCell::new(None::<(Pixels, ShapedLine)>));
        let painted = layout.clone();
        let index = move |x: Pixels| {
            layout
                .borrow()
                .as_ref()
                .map_or(0, |(origin, line)| line.closest_index_for_x(x - *origin))
        };
        let click_index = index.clone();
        div()
            .id("search-editor")
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .h(sp(24.))
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    let offset = click_index(e.position.x).min(s.input.len());
                    if s.dropdown != Dropdown::SearchDropdown || s.search_state.titles.is_none() {
                        s.open_search();
                    }
                    if e.click_count > 1 {
                        s.search_state.anchor = 0;
                        s.search_state.caret = s.input.len();
                    } else if s.input.is_char_boundary(offset) {
                        s.search_state.move_to(offset, e.modifiers.shift);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.dragging() && s.active_input == ActiveInput::Search {
                    let offset = index(e.position.x).min(s.input.len());
                    if s.input.is_char_boundary(offset) {
                        s.search_state.move_to(offset, true);
                        cx.notify();
                    }
                }
            }))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let style = window.text_style();
                        let run = TextRun {
                            len: text.len(),
                            font: style.font(),
                            color: cha(if empty { FG_TERTIARY } else { FG_PRIMARY }),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            text,
                            style.font_size.to_pixels(window.rem_size()),
                            &[run],
                            None,
                        );
                        let scroll =
                            (line.x_for_index(caret) + px(2.) - bounds.size.width).max(px(0.));
                        let x = bounds.left() - scroll;
                        if focused {
                            let start = x + line.x_for_index(selection.start);
                            let end = x + line.x_for_index(selection.end);
                            let color = if selection.is_empty() {
                                ca(FG_PRIMARY)
                            } else {
                                ca(ACCENT_SOFT)
                            };
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(start, bounds.top()),
                                    size((end - start).max(px(1.5)), bounds.size.height),
                                ),
                                color,
                            ));
                        }
                        let _ = line.paint(
                            point(x, bounds.top()),
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        *painted.borrow_mut() = Some((x, line));
                    },
                )
                .size_full(),
            )
    }

    pub(super) fn render_search_dropdown(&self, cx: &Context<Self>) -> Stateful<Div> {
        let state = &self.search_state;
        let mut panel = div()
            .id("search-dropdown-box")
            .absolute()
            .top(sp(54.))
            .left_0()
            .right_0()
            .p(sp(10.))
            .rounded(sp(16.))
            .bg(glass_modal_bg())
            .border_1()
            .border_color(ca(BORDER_GLASS))
            .shadow(glass_shadow_lg())
            .occlude()
            .flex()
            .flex_col()
            .gap(sp(3.))
            .on_click(|_, _, cx| cx.stop_propagation());
        let item = |i: usize| {
            row()
                .id(("search-choice", i))
                .min_w_0()
                .gap(sp(10.))
                .px(sp(10.))
                .rounded(sp(9.))
                .when(state.highlighted == Some(i), |d| d.bg(ca(ACCENT_BORDER)))
                .cursor_pointer()
                .hover(|d| d.bg(ca(SURFACE_HOVER)))
        };
        if let Some(titles) = &state.titles {
            for (i, m) in titles.iter().enumerate() {
                let meta = m.clone();
                let info = match &m.year {
                    Some(year) => format!("{} ({})", m.kind, year),
                    None => m.kind.clone(),
                };
                let poster = div()
                    .w(sp(34.))
                    .h(sp(50.))
                    .rounded(sp(5.))
                    .overflow_hidden()
                    .flex_shrink_0()
                    .bg(ca(SURFACE))
                    .flex()
                    .items_center()
                    .justify_center();
                let poster = if let Some(image) = m
                    .poster
                    .as_ref()
                    .and_then(|url| self.loaded_art_in(url, crate::ArtBucket::Poster))
                {
                    poster.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
                } else {
                    poster.child(icons::icon(icons::TV, 18., cha(FG_SECONDARY)))
                };
                panel = panel.child(
                    item(i)
                        .on_hover(Self::details_hover(m, None, cx))
                        .h(sp(60.))
                        .child(poster)
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(m.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(ca(FG_SECONDARY))
                                        .truncate()
                                        .child(info),
                                ),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.choose_search_title(meta.clone());
                            cx.notify();
                        })),
                );
            }
            let hint = if state.pending > 0 && titles.is_empty() {
                "Searching…"
            } else if titles.is_empty() {
                "Press Enter to search all catalogs"
            } else {
                "Press Enter for all results"
            };
            panel.child(
                div()
                    .text_xs()
                    .px(sp(10.))
                    .py(sp(6.))
                    .text_color(ca(FG_SECONDARY))
                    .child(hint),
            )
        } else {
            panel = panel.child(
                row()
                    .justify_between()
                    .px(sp(10.))
                    .py(sp(6.))
                    .text_xs()
                    .text_color(ca(FG_SECONDARY))
                    .child("Recent searches")
                    .child(
                        div()
                            .id("clear-search-history")
                            .cursor_pointer()
                            .hover(|s| s.text_color(ca(FG_PRIMARY)))
                            .child("Clear history")
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.data.search_history.clear();
                                s.dropdown = Dropdown::None;
                                s.save();
                                cx.notify();
                            })),
                    ),
            );
            for (i, q) in self.data.search_history.iter().enumerate() {
                let query = q.clone();
                panel = panel.child(
                    item(i)
                        .h(sp(34.))
                        .text_sm()
                        .child(icons::icon(icons::SEARCH, 15., cha(FG_SECONDARY)))
                        .child(div().min_w_0().truncate().child(q.clone()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.input = query.clone();
                            s.search();
                            cx.notify();
                        })),
                );
            }
            panel
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Meta, SearchState, adjacent, best_matches};

    #[test]
    fn selection_replaces_complete_graphemes_in_both_directions() {
        let mut text = "a👩‍🚀é".to_owned();
        let mut state = SearchState::default();
        state.move_to(1, false);
        state.move_to(adjacent(&text, 1, true, false), true);
        assert_eq!(&text[state.selection()], "👩‍🚀");
        state.replace(&mut text, "b");
        assert_eq!(text, "abé");
        state.move_to(0, true);
        state.replace(&mut text, "");
        assert_eq!(text, "é");
        assert_eq!(adjacent(&text, text.len(), false, false), 0);
    }

    #[test]
    fn equally_ranked_movies_leave_room_for_series_in_either_response_order() {
        let mut items: Vec<_> = (0..super::MAX_TITLES)
            .map(|i| Meta {
                id: i.to_string(),
                name: "Supernatural".into(),
                kind: "movie".into(),
                ..Default::default()
            })
            .collect();
        items.push(Meta {
            kind: "series".into(),
            ..items[0].clone()
        });
        for _ in 0..2 {
            let matches = best_matches("supernat", items.iter(), true);
            assert_ne!(matches[0].kind, matches[1].kind);
            items.reverse();
        }
    }

    #[test]
    fn fuzzy_search_deduplicates_and_prefers_titles_that_start_with_query() {
        let title = |name: &str| Meta {
            id: name.into(),
            name: name.into(),
            ..Default::default()
        };
        let items = [
            title("A supernatural story"),
            title("Supernatural"),
            title("Supernatural"),
            title("Other"),
        ];
        let matches = best_matches("super", items.iter(), false);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].name, "Supernatural");
        assert_eq!(best_matches("spntrl", items.iter(), false).len(), 2);
    }
}
