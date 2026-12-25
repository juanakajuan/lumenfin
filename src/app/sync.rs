use super::{AccountSecurityFormState, Message, Modal, Session};
use crate::{
    profiles, server,
    store::{Data, Entry},
    sync,
};
use std::time::Instant;

#[derive(Debug)]
pub struct SyncFullOutcome {
    pub pulled: sync::SyncPullResponse,
    pub pushed: usize,
    pub followup: bool,
    pub ack: Option<sync::PushAck>,
    pub force_full_followup: bool,
}

#[derive(Debug)]
pub struct SyncFullError {
    pub error: String,
    pub failure: Option<Box<sync::PushBatchFailure>>,
    pub ack: Option<Box<sync::PushAck>>,
    pub was_full_push: bool,
}

#[derive(Debug)]
pub enum SyncPushOutcome {
    Ack(sync::PushAck),
    Failed {
        error: String,
        failure: Option<Box<sync::PushBatchFailure>>,
    },
}

pub(crate) fn build_sync_push_plan(data: &Data) -> (sync::PushPayload, bool) {
    let Some(account) = data.sync_account.as_ref() else {
        return (sync::PushPayload::default(), false);
    };
    let full_push = data.pending_sync.full_push_needed
        || (account.cursor == 0 && !data.pending_sync.has_granular_changes());
    if full_push {
        (sync::build_push_payload(data), true)
    } else {
        (sync::build_pending_push_payload(data), false)
    }
}

pub(crate) fn execute_sync_full(
    account: &sync::SyncAccount,
    cursor: i64,
    payload: &sync::PushPayload,
    is_full_push: bool,
) -> Result<SyncFullOutcome, Box<SyncFullError>> {
    if cursor == 0 {
        let initial = sync::pull_since(account, 0).map_err(|error| {
            Box::new(SyncFullError {
                error,
                failure: None,
                ack: None,
                was_full_push: is_full_push,
            })
        })?;
        if initial.cursor != 0 || payload.is_empty() {
            let legacy_library_only = initial.lists.is_empty()
                && initial.list_items.is_empty()
                && !initial.library.is_empty();
            let followup = !payload.is_empty() || legacy_library_only;
            return Ok(SyncFullOutcome {
                pulled: initial,
                pushed: 0,
                followup,
                ack: None,
                force_full_followup: (is_full_push && !payload.is_empty()) || legacy_library_only,
            });
        }
    }
    let (pushed, ack) = if payload.is_empty() {
        (0, None)
    } else {
        let (result, mut ack) = sync::push_batch_resumable(account, payload).map_err(|failure| {
            Box::new(SyncFullError {
                error: failure.error.clone(),
                failure: Some(failure),
                ack: None,
                was_full_push: is_full_push,
            })
        })?;
        ack.was_full_push = is_full_push;
        let count = result.applied_progress
            + result.applied_library
            + result.applied_lists
            + result.applied_list_items
            + result.applied_release_notifications
            + result.applied_ratings;
        (count, Some(ack))
    };
    let pulled = sync::pull_since(account, cursor).map_err(|error| {
        Box::new(SyncFullError {
            error,
            failure: None,
            ack: ack.clone().map(Box::new),
            was_full_push: is_full_push,
        })
    })?;
    Ok(SyncFullOutcome {
        pulled,
        pushed,
        followup: false,
        ack,
        force_full_followup: false,
    })
}

pub(crate) fn apply_sync_full_error(data: &mut Data, err: &SyncFullError) -> bool {
    if let Some(ack) = err.ack.as_deref() {
        sync::apply_push_ack(data, ack)
    } else if let Some(failure) = err.failure.as_deref() {
        sync::apply_partial_push_failure(data, failure, err.was_full_push)
    } else {
        false
    }
}

pub(super) fn pull_requires_save(data: &Data, pulled: &sync::SyncPullResponse) -> bool {
    data.sync_account
        .as_ref()
        .is_some_and(|account| !account.ratings_backfilled || pulled.cursor > account.cursor)
        || !pulled.progress.is_empty()
        || !pulled.library.is_empty()
        || !pulled.lists.is_empty()
        || !pulled.list_items.is_empty()
        || !pulled.release_notifications.is_empty()
        || !pulled.ratings.is_empty()
}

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

pub(super) fn handle_sync_push(data: &mut Data, outcome: SyncPushOutcome) -> (String, bool) {
    match outcome {
        SyncPushOutcome::Ack(ack) => {
            if let Some(account) = &mut data.sync_account {
                account.last_synced_at_ms = chrono::Utc::now().timestamp_millis();
            }
            let cleared = sync::apply_push_ack(data, &ack);
            ("Synced".into(), cleared)
        }
        SyncPushOutcome::Failed { error, failure } => {
            let changed = failure
                .as_deref()
                .is_some_and(|f| sync::apply_partial_push_failure(data, f, false));
            (error, changed)
        }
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
        let (payload, is_full_push) = build_sync_push_plan(&self.data);
        let cursor = account.pull_cursor();
        self.sync_generation = self.sync_generation.wrapping_add(1);
        let g = self.sync_generation;
        self.sync_busy = true;
        self.sync_pending = false;
        self.sync_pending_silent = true;
        self.sync_status_text = Some("Syncing…".into());
        self.task(move || {
            let result = execute_sync_full(&account, cursor, &payload, is_full_push);
            Message::SyncFull(g, silent, result)
        });
    }

    fn push_changes(&mut self, build: impl FnOnce(&Data) -> sync::PushPayload) {
        let Some(account) = self.data.sync_account.clone() else {
            return;
        };
        if account.cursor == 0 {
            self.sync_now(true);
            return;
        }
        let payload = build(&self.data);
        if !payload.is_empty() {
            self.send_batch(account, payload);
        }
    }

    fn send_batch(&self, account: sync::SyncAccount, payload: sync::PushPayload) {
        let g = self.sync_generation;
        self.task(move || {
            let outcome = match sync::push_batch_resumable(&account, &payload) {
                Ok((_, ack)) => SyncPushOutcome::Ack(ack),
                Err(failure) => SyncPushOutcome::Failed {
                    error: failure.error.clone(),
                    failure: Some(failure),
                },
            };
            Message::SyncPushed(g, outcome)
        });
    }

    pub fn sync_lists_now(&mut self) {
        self.push_changes(|data| {
            let (lists, list_items) = sync::build_pending_lists_push_payload(data);
            sync::PushPayload {
                lists,
                list_items,
                ..Default::default()
            }
        });
    }

    pub fn sync_release_notifications_now(&mut self, include_lists: bool) {
        self.push_changes(|data| {
            let mut payload = sync::PushPayload {
                release_notifications: sync::build_pending_release_notifications_push_payload(data),
                ..Default::default()
            };
            if include_lists {
                (payload.lists, payload.list_items) = sync::build_pending_lists_push_payload(data);
            }
            payload
        });
    }

    pub fn sync_ratings_now(&mut self) {
        self.push_changes(|data| sync::PushPayload {
            ratings: sync::build_pending_ratings_push_payload(data),
            ..Default::default()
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
        self.data.pending_sync.mark_progress(record.clone());
        let g = self.sync_generation;
        self.last_sync_push_at = Some(Instant::now());
        self.task(move || {
            let outcome = match sync::push_progress(&account, &record) {
                Ok(_) => SyncPushOutcome::Ack(sync::PushAck::from_single_progress(&record)),
                Err(error) => SyncPushOutcome::Failed {
                    error,
                    failure: None,
                },
            };
            Message::SyncPushed(g, outcome)
        });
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
        for record in &records {
            self.data.pending_sync.mark_progress(record.clone());
        }
        self.last_sync_push_at = Some(Instant::now());
        self.send_batch(
            account,
            sync::PushPayload {
                progress: records,
                ..Default::default()
            },
        );
    }

    pub fn sign_out_sync(&mut self) {
        let old = self.data.sync_account.take();
        self.data.pending_sync.clear();
        self.sync_generation = self.sync_generation.wrapping_add(1);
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
            std::thread::spawn(move || {
                let _ = sync::logout(&acc);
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
