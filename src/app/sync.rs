use super::{AccountSecurityFormState, Message, Modal, Session};
use crate::{
    profiles, server,
    store::{Data, Entry},
    sync,
};
use std::time::Instant;

pub(super) fn apply_sync_pull(
    data: &mut Data,
    pulled: sync::SyncPullResponse,
) -> sync::MergeSummary {
    let summary = sync::merge_remote(
        data,
        pulled.progress,
        pulled.library,
        pulled.lists,
        pulled.list_items,
        pulled.release_notifications,
        pulled.ratings,
    );
    if let Some(account) = &mut data.sync_account {
        account.cursor = account.cursor.max(pulled.cursor);
        account.ratings_backfilled = true;
        account.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
    }
    summary
}

pub(super) fn handle_progress_push(
    data: &mut Data,
    result: Result<sync::ProgressPutResponse, String>,
) -> String {
    match result {
        Ok(_) => {
            if let Some(account) = &mut data.sync_account {
                account.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
            }
            "Synced".into()
        }
        Err(err) => err,
    }
}

impl Session {
    pub fn open_change_password_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.clear_secrets();
        self.account_security_form.revoke_other_sessions = true;
        self.open_modal(Modal::ChangePassword);
    }

    pub fn submit_change_password(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            self.account_security_form.error = Some("Sign in to Lumenfin Sync first.".into());
            return;
        };
        let current = self.account_security_form.current_password.clone();
        let next = self.account_security_form.new_password.clone();
        let confirm = self.account_security_form.confirm_password.clone();
        let revoke_others = self.account_security_form.revoke_other_sessions;
        if let Err(err) = sync::validate_password_change(&current, &next, &confirm) {
            self.account_security_form.error = Some(err);
            return;
        }
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncPasswordChanged(
                g,
                sync::change_password(&account, &current, &next, &confirm, revoke_others),
            )
        });
    }

    pub fn open_active_sessions_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.error = None;
        self.open_modal(Modal::ActiveSessions);
        self.refresh_active_sessions();
    }

    pub fn refresh_active_sessions(&mut self) {
        if self.account_security_form.sessions_loading {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.sessions_loading = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || Message::SyncSessionsLoaded(g, sync::list_sessions(&account)));
    }

    pub fn revoke_other_sync_sessions(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncOtherSessionsRevoked(g, sync::revoke_other_sessions(&account))
        });
    }

    pub fn revoke_single_sync_session(&mut self, session_id: String) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            let res = sync::revoke_session(&account, &session_id);
            Message::SyncSessionRevoked(g, session_id, res)
        });
    }

    pub fn export_account_data(&mut self) {
        let Some(dir) = dirs::download_dir().or_else(dirs::home_dir) else {
            self.show_toast("Could not locate your Downloads or Home directory.");
            return;
        };
        let snapshot = self.data.clone();
        let account = self.data.sync_account.clone();
        let g = self.sync_generation;
        self.show_toast("Exporting account data…");
        self.task(move || {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let cloud = account
                .as_ref()
                .and_then(|acc| sync::export_cloud_account(acc).ok());
            let included_cloud = cloud.is_some();
            let export = profiles::build_account_export(&snapshot, cloud, now_ms);
            let res =
                profiles::write_account_export(&dir, &export).map(|path| (path, included_cloud));
            Message::SyncAccountExported(g, res)
        });
    }

    pub fn open_clear_cloud_history_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.error = None;
        self.open_modal(Modal::ConfirmClearCloudHistory);
    }

    pub fn confirm_clear_cloud_history(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.sync_busy = true;
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || Message::SyncHistoryCleared(g, sync::clear_cloud_history(&account)));
    }

    pub fn open_delete_account_modal(&mut self) {
        if self.data.sync_account.is_none() {
            self.show_toast("Sign in to Lumenfin Sync first.");
            return;
        }
        self.account_security_form.delete_password.clear();
        self.account_security_form.error = None;
        self.open_modal(Modal::DeleteAccount);
    }

    pub fn submit_delete_account(&mut self) {
        if self.account_security_form.busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let password = self.account_security_form.delete_password.clone();
        if password.is_empty() {
            self.account_security_form.error =
                Some("Enter your password to confirm account deletion.".into());
            return;
        }
        self.account_security_form.busy = true;
        self.account_security_form.error = None;
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncAccountDeleted(g, sync::delete_account(&account, &password))
        });
    }

    pub fn submit_sync_auth(&mut self) {
        if self.sync_busy {
            return;
        }
        let server_url = self.sync_server_input.trim().to_owned();
        let email = self.sync_email_input.trim().to_owned();
        let password = self.sync_password_input.clone();
        let confirm = self.sync_confirm_password_input.clone();
        let register_mode = self.sync_register_mode;
        if email.is_empty() || password.is_empty() {
            self.show_toast("Enter your email and password.");
            return;
        }
        if register_mode && let Err(err) = sync::validate_registration(&email, &password, &confirm)
        {
            self.show_toast(err);
            return;
        }
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = true;
        self.sync_status_text = Some(if register_mode {
            "Creating account…".into()
        } else {
            "Signing in…".into()
        });
        self.task(move || {
            let res = if register_mode {
                sync::register(&server_url, &email, &password, &confirm)
            } else {
                sync::login(&server_url, &email, &password)
            };
            Message::SyncAuth(g, res)
        });
    }

    pub fn sync_now(&mut self, silent: bool) {
        if self.sync_busy {
            self.sync_pending = true;
            if !silent {
                self.sync_pending_silent = false;
            }
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let payload = sync::build_push_payload(&self.data);
        let cursor = account.pull_cursor();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = true;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = Some("Syncing…".into());
        self.task(move || {
            let result = (|| -> Result<(sync::SyncPullResponse, usize, usize, bool), String> {
                if cursor == 0 {
                    let initial_pull = sync::pull_since(&account, 0)?;
                    if initial_pull.cursor == 0 && !payload.is_empty() {
                        let pushed = sync::push_batch(
                            &account,
                            &payload.progress,
                            &payload.library,
                            &payload.lists,
                            &payload.list_items,
                            &payload.release_notifications,
                            &payload.ratings,
                        )?;
                        let pulled = sync::pull_since(&account, 0)?;
                        let pushed_lists = pushed.applied_library
                            + pushed.applied_lists
                            + pushed.applied_list_items
                            + pushed.applied_release_notifications
                            + pushed.applied_ratings;
                        return Ok((pulled, pushed.applied_progress, pushed_lists, false));
                    }
                    let needs_followup_push = !payload.is_empty()
                        || (initial_pull.lists.is_empty()
                            && initial_pull.list_items.is_empty()
                            && !initial_pull.library.is_empty());
                    return Ok((initial_pull, 0, 0, needs_followup_push));
                }
                let mut pushed_progress = 0usize;
                let mut pushed_lists = 0usize;
                if !payload.is_empty() {
                    let pushed = sync::push_batch(
                        &account,
                        &payload.progress,
                        &payload.library,
                        &payload.lists,
                        &payload.list_items,
                        &payload.release_notifications,
                        &payload.ratings,
                    )?;
                    pushed_progress = pushed.applied_progress;
                    pushed_lists = pushed.applied_library
                        + pushed.applied_lists
                        + pushed.applied_list_items
                        + pushed.applied_release_notifications
                        + pushed.applied_ratings;
                }
                let pulled = sync::pull_since(&account, cursor)?;
                Ok((pulled, pushed_progress, pushed_lists, false))
            })();
            Message::SyncFull(g, silent, result)
        });
    }

    pub fn sync_lists_now(&mut self) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let (lists, list_items) = sync::build_lists_push_payload(&self.data);
        if lists.is_empty() && list_items.is_empty() {
            return;
        }
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncListsPushed(
                g,
                sync::push_batch(&account, &[], &[], &lists, &list_items, &[], &[]),
            )
        });
    }

    pub fn sync_release_notifications_now(&mut self, include_lists: bool) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let release_notifications = sync::build_release_notifications_push_payload(&self.data);
        let (lists, list_items) = if include_lists {
            sync::build_lists_push_payload(&self.data)
        } else {
            (Vec::new(), Vec::new())
        };
        if lists.is_empty() && list_items.is_empty() && release_notifications.is_empty() {
            return;
        }
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncListsPushed(
                g,
                sync::push_batch(
                    &account,
                    &[],
                    &[],
                    &lists,
                    &list_items,
                    &release_notifications,
                    &[],
                ),
            )
        });
    }

    pub fn sync_ratings_now(&mut self) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let ratings = sync::build_ratings_push_payload(&self.data);
        if ratings.is_empty() {
            return;
        }
        let g = self.sync_generation;
        self.task(move || {
            Message::SyncListsPushed(
                g,
                sync::push_batch(&account, &[], &[], &[], &[], &[], &ratings),
            )
        });
    }

    pub fn sync_pull_background(&mut self) {
        if self.sync_busy {
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let cursor = account.pull_cursor();
        let g = self.sync_generation;
        self.sync_busy = true;
        self.task(move || Message::SyncPull(g, sync::pull_since(&account, cursor)));
    }

    pub fn push_entry_to_sync(&mut self, entry: &Entry) {
        if self.data.sync_account.is_none() {
            return;
        }
        let record = sync::entry_to_record(entry);
        self.push_record_to_sync(record);
    }

    pub fn push_record_to_sync(&mut self, record: sync::ProgressRecord) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let g = self.sync_generation;
        self.last_sync_push_at = Some(Instant::now());
        self.task(move || Message::SyncProgressPushed(g, sync::push_progress(&account, &record)));
    }

    pub fn push_records_to_sync(&mut self, records: Vec<sync::ProgressRecord>) {
        if records.is_empty() {
            return;
        }
        if records.len() == 1 {
            if let Some(record) = records.into_iter().next() {
                self.push_record_to_sync(record);
            }
            return;
        }
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        let g = self.sync_generation;
        self.last_sync_push_at = Some(Instant::now());
        self.task(move || {
            let res = sync::push_batch(&account, &records, &[], &[], &[], &[], &[]).map(|resp| {
                sync::ProgressPutResponse {
                    cursor: resp.cursor,
                    applied: resp.applied_progress > 0,
                    record: None,
                }
            });
            Message::SyncProgressPushed(g, res)
        });
    }

    pub fn sign_out_sync(&mut self) {
        let old = self.data.sync_account.take();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = false;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = None;
        self.sync_password_input.clear();
        self.sync_confirm_password_input.clear();
        self.account_security_form = AccountSecurityFormState::default();
        self.save();
        self.show_toast("Signed out of Lumenfin Sync.");
        if let Some(acc) = old {
            self.task(move || {
                let _ = sync::logout(&acc);
                Message::SyncLoggedOut(g)
            });
        }
    }

    pub fn discover_cast_devices(&mut self) {
        self.devices_generation = self.devices_generation.wrapping_add(1);
        let g = self.devices_generation;
        self.task(move || Message::Devices(g, server::devices()));
    }

    pub fn cast_to_device(&mut self, device: server::Device, url: url::Url) {
        self.cast_generation = self.cast_generation.wrapping_add(1);
        let g = self.cast_generation;
        self.task(move || Message::Cast(g, server::cast(&device, &url)));
    }
}
