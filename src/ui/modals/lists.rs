use super::{DangerBannerTone, DangerConfirmSpec, modal_footer};
use crate::{
    ActiveInput, Session,
    addon::Meta,
    ui::{components::*, icons, theme::*},
};
use gpui::{prelude::*, *};

struct ListNameModalSpec {
    modal_title: &'static str,
    subtitle: Option<String>,
    input_id: &'static str,
    placeholder: &'static str,
    cancel_id: &'static str,
    submit_btn: Stateful<Div>,
}

impl Session {
    fn render_list_name_modal(&self, spec: ListNameModalSpec, cx: &Context<Self>) -> Stateful<Div> {
        let body = column()
            .gap(sp(16.))
            .when_some(spec.subtitle, |d, text| {
                d.child(div().text_sm().text_color(ca(FG_SECONDARY)).child(text))
            })
            .child(form_input_field(
                InputFieldProps {
                    id: spec.input_id,
                    label: "List Name",
                    placeholder: spec.placeholder,
                    value: &self.list_name_input,
                    masked: false,
                    target: ActiveInput::ListName,
                },
                self.active_input == ActiveInput::ListName,
                cx,
            ))
            .when_some(self.list_modal_error.as_deref(), |d, err| {
                d.child(inline_error_banner(err))
            })
            .child(modal_footer(spec.cancel_id, "Cancel", spec.submit_btn, cx));

        self.modal_shell(spec.modal_title, 440., body, cx)
    }

    pub(super) fn render_create_list_modal(
        &self,
        attach_meta: Option<Meta>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.render_list_name_modal(
            ListNameModalSpec {
                modal_title: "New List",
                subtitle: attach_meta
                    .map(|meta| format!("Create a list and add \"{}\" to it.", meta.name)),
                input_id: "create-list-name",
                placeholder: "e.g. Weekend Movies, Sci-Fi...",
                cancel_id: "create-list-cancel",
                submit_btn: accent_pill_btn(
                    "create-list-submit",
                    Some(icons::ADD),
                    "Create",
                    cx,
                    |s, _| s.submit_create_list(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Create new custom list"),
            },
            cx,
        )
    }

    pub(super) fn render_rename_list_modal(
        &self,
        _list_id: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.render_list_name_modal(
            ListNameModalSpec {
                modal_title: "Rename List",
                subtitle: None,
                input_id: "rename-list-name",
                placeholder: "Enter list name",
                cancel_id: "rename-list-cancel",
                submit_btn: accent_pill_btn(
                    "rename-list-submit",
                    Some(icons::CHECK),
                    "Save",
                    cx,
                    |s, _| s.submit_rename_list(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Save new list name"),
            },
            cx,
        )
    }

    pub(super) fn render_delete_list_modal(
        &self,
        list_id: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let name = self
            .data
            .custom_list_by_id(&list_id)
            .map_or("this list", |list| list.name.as_str())
            .to_owned();
        let count = self.data.list_item_count(&list_id);
        let detail = format!(
            "This removes the list and its {count} saved {} from this list. Titles in other lists stay untouched.",
            if count == 1 { "title" } else { "titles" },
        );

        self.confirm_danger_modal(
            DangerConfirmSpec {
                modal_title: "Delete List",
                width: 440.,
                banner_tone: DangerBannerTone::Danger,
                banner_heading: Some(format!("Delete \"{name}\"?")),
                banner_body: detail,
                extra: None,
                error: None,
                cancel_id: "delete-list-cancel",
                confirm_btn: danger_pill_btn(
                    "delete-list-confirm",
                    Some(icons::TRASH),
                    "Delete",
                    cx,
                    |s, _| s.submit_delete_list(),
                )
                .flex_1()
                .h(sp(42.))
                .tip("Delete this custom list"),
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::modals::{account::short_session_label, format_session_timestamp};

    #[test]
    fn format_session_timestamp_handles_invalid_and_valid_epochs() {
        assert_eq!(format_session_timestamp(0), "Unknown");
        assert_eq!(format_session_timestamp(-500), "Unknown");
        let formatted = format_session_timestamp(1_700_000_000_000);
        assert_ne!(formatted, "Unknown");
        assert!(formatted.contains("2023"));
    }

    #[test]
    fn short_session_label_truncates_id_prefix() {
        assert_eq!(short_session_label(""), "Session");
        assert_eq!(
            short_session_label("abcdef0123456789abcdef01"),
            "Session #abcdef01"
        );
    }
}
