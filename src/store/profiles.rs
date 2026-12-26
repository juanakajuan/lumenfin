use super::model::{Data, ProfilePayload, StoredProfile};
use crate::profiles::{
    CloneAddonsMode, CloneAddonsResult, MAIN_PROFILE_ID, PROFILE_NAME_MAX_CHARS, PinCode, PinHash,
    ProfileAvatarColor, ProfileId, ProfileLockTimeout, ProfileMeta, validate_profile_name,
};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};

fn sanitize_stored_profile_name(raw: &str, id: &ProfileId, ordinal: usize) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(PROFILE_NAME_MAX_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        if id.as_str() == MAIN_PROFILE_ID {
            "Main Profile".to_owned()
        } else {
            format!("Profile {ordinal}")
        }
    } else {
        trimmed.to_owned()
    }
}

impl Data {
    pub fn payload(&self, id: &ProfileId) -> Option<&ProfilePayload> {
        let stored = self.profiles.iter().find(|p| &p.meta.id == id)?;
        if stored.meta.id == self.active_profile_id {
            Some(self.active.as_ref())
        } else {
            stored.payload.as_deref()
        }
    }

    pub fn payload_mut(&mut self, id: &ProfileId) -> Option<&mut ProfilePayload> {
        let idx = self.profiles.iter().position(|p| &p.meta.id == id)?;
        self.bump_revision();
        if self.profiles[idx].meta.id == self.active_profile_id {
            Some(Arc::make_mut(&mut self.active))
        } else {
            Some(Arc::make_mut(
                self.profiles[idx]
                    .payload
                    .get_or_insert_with(|| Arc::new(ProfilePayload::default())),
            ))
        }
    }

    pub fn all_payloads(&self) -> impl Iterator<Item = &ProfilePayload> {
        let active_id = &self.active_profile_id;
        std::iter::once(self.active.as_ref()).chain(
            self.profiles
                .iter()
                .filter(move |p| &p.meta.id != active_id)
                .filter_map(|p| p.payload.as_deref()),
        )
    }

    pub fn all_payloads_mut(&mut self) -> impl Iterator<Item = &mut ProfilePayload> {
        self.bump_revision();
        let active_id = &self.active_profile_id;
        std::iter::once(Arc::make_mut(&mut self.active)).chain(
            self.profiles
                .iter_mut()
                .filter(move |p| &p.meta.id != active_id)
                .filter_map(|p| p.payload.as_mut().map(Arc::make_mut)),
        )
    }

    pub fn normalize_profiles(&mut self) {
        self.bump_revision();
        let mut seen = HashSet::new();
        let mut normalized = Vec::new();
        let previous = std::mem::take(&mut self.profiles);

        for mut profile in previous {
            if ProfileId::parse(profile.meta.id.as_str()).is_err() {
                let candidate = if !seen.contains(&ProfileId::main()) {
                    ProfileId::main()
                } else {
                    let mut generated = ProfileId::generate();
                    while seen.contains(&generated) {
                        generated = ProfileId::generate();
                    }
                    generated
                };
                profile.meta.id = candidate;
            }
            if !seen.insert(profile.meta.id.clone()) {
                continue;
            }
            profile.meta.name = sanitize_stored_profile_name(
                &profile.meta.name,
                &profile.meta.id,
                normalized.len() + 1,
            );
            normalized.push(profile);
        }

        if normalized.is_empty() {
            normalized.push(StoredProfile {
                meta: ProfileMeta::main_default(),
                payload: None,
            });
            self.active_profile_id = ProfileId::main();
        } else if !normalized
            .iter()
            .any(|p| p.meta.id == self.active_profile_id)
        {
            let fallback_idx = normalized
                .iter()
                .position(|p| p.meta.id.as_str() == MAIN_PROFILE_ID)
                .unwrap_or(0);
            self.active_profile_id = normalized[fallback_idx].meta.id.clone();
            if self.active.is_empty()
                && let Some(payload) = normalized[fallback_idx].payload.take()
            {
                self.active = payload;
            }
        }

        for profile in &mut normalized {
            if profile.meta.id == self.active_profile_id {
                profile.payload = None;
            } else {
                profile
                    .payload
                    .get_or_insert_with(|| Arc::new(ProfilePayload::default()));
            }
        }

        if !normalized.iter().any(|p| p.meta.is_admin) {
            if let Some(active) = normalized
                .iter_mut()
                .find(|p| p.meta.id == self.active_profile_id)
            {
                active.meta.is_admin = true;
            } else if let Some(first) = normalized.first_mut() {
                first.meta.is_admin = true;
            }
        }

        self.profiles = normalized;

        let migration_now_ms = chrono::Utc::now().timestamp_millis().max(1);
        for payload in self.all_payloads_mut() {
            payload.migrate_legacy_library(migration_now_ms);
            payload.normalize_history_metas();
            payload.sanitize();
        }
    }

    pub fn active_profile(&self) -> &ProfileMeta {
        static FALLBACK: OnceLock<ProfileMeta> = OnceLock::new();
        self.profiles
            .iter()
            .find(|p| p.meta.id == self.active_profile_id)
            .or_else(|| self.profiles.first())
            .map(|p| &p.meta)
            .unwrap_or_else(|| FALLBACK.get_or_init(ProfileMeta::main_default))
    }

    pub fn profile_meta(&self, id: &ProfileId) -> Option<&ProfileMeta> {
        self.profiles
            .iter()
            .find(|p| &p.meta.id == id)
            .map(|p| &p.meta)
    }

    pub fn profile_counts(&self, id: &ProfileId) -> (usize, usize, usize) {
        self.payload(id).map_or((0, 0, 0), |payload| {
            (
                payload.total_saved_titles_count(),
                payload.history.len(),
                payload.addons.len(),
            )
        })
    }

    pub fn create_profile(
        &mut self,
        name: &str,
        color: ProfileAvatarColor,
        copy_addons_from_active: bool,
    ) -> Result<ProfileMeta, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let clean_name = validate_profile_name(name)?;
        let normalized_name = clean_name.to_lowercase();
        if self
            .profiles
            .iter()
            .any(|p| p.meta.name.to_lowercase() == normalized_name)
        {
            return Err("A profile with that name already exists.".to_owned());
        }

        let mut id = ProfileId::generate();
        while self.profiles.iter().any(|p| p.meta.id == id) {
            id = ProfileId::generate();
        }

        let addons = if copy_addons_from_active {
            self.addons.clone()
        } else {
            self.addons
                .iter()
                .filter(|addon| addon.url.as_str() == crate::CINEMA)
                .cloned()
                .collect()
        };

        let meta = ProfileMeta {
            id,
            name: clean_name,
            avatar_color: color,
            is_admin: false,
            pin_hash: None,
            lock_timeout: ProfileLockTimeout::default(),
        };
        let payload = ProfilePayload {
            addons,
            ..ProfilePayload::default()
        };
        self.profiles.push(StoredProfile {
            meta: meta.clone(),
            payload: Some(Arc::new(payload)),
        });
        Ok(meta)
    }

    pub fn update_profile(
        &mut self,
        id: &ProfileId,
        name: &str,
        color: ProfileAvatarColor,
    ) -> Result<(), String> {
        let clean_name = validate_profile_name(name)?;
        let idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let normalized_name = clean_name.to_lowercase();
        if self
            .profiles
            .iter()
            .enumerate()
            .any(|(i, p)| i != idx && p.meta.name.to_lowercase() == normalized_name)
        {
            return Err("A profile with that name already exists.".to_owned());
        }
        self.profiles[idx].meta.name = clean_name;
        self.profiles[idx].meta.avatar_color = color;
        Ok(())
    }

    pub fn set_profile_pin(&mut self, id: &ProfileId, pin: &PinCode) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if profile.meta.pin_hash.is_some() {
            return Err("A PIN is already set for this profile.".to_owned());
        }
        profile.meta.pin_hash = Some(PinHash::from_pin(pin)?);
        Ok(())
    }

    pub fn change_profile_pin(
        &mut self,
        id: &ProfileId,
        current: &PinCode,
        next: &PinCode,
    ) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let Some(existing) = &profile.meta.pin_hash else {
            return Err("This profile does not have a PIN set.".to_owned());
        };
        if !existing.verify(current) {
            return Err("Current PIN is incorrect.".to_owned());
        }
        profile.meta.pin_hash = Some(PinHash::from_pin(next)?);
        Ok(())
    }

    pub fn remove_profile_pin(&mut self, id: &ProfileId, current: &PinCode) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        let Some(existing) = &profile.meta.pin_hash else {
            return Err("This profile does not have a PIN set.".to_owned());
        };
        if !existing.verify(current) {
            return Err("Current PIN is incorrect.".to_owned());
        }
        profile.meta.pin_hash = None;
        Ok(())
    }

    pub fn verify_profile_pin(&self, id: &ProfileId, pin: &PinCode) -> bool {
        self.profile_meta(id)
            .and_then(|meta| meta.pin_hash.as_ref())
            .is_some_and(|hash| hash.verify(pin))
    }

    pub fn set_profile_lock_timeout(
        &mut self,
        id: &ProfileId,
        timeout: ProfileLockTimeout,
    ) -> Result<(), String> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        profile.meta.lock_timeout = timeout;
        Ok(())
    }

    pub fn switch_profile(&mut self, target_id: &ProfileId) -> Result<bool, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let target_idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == target_id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if self.active_profile_id == *target_id {
            return Ok(false);
        }
        let current_idx = self
            .profiles
            .iter()
            .position(|p| p.meta.id == self.active_profile_id);
        let mut incoming = self.profiles[target_idx]
            .payload
            .take()
            .unwrap_or_else(|| Arc::new(ProfilePayload::default()));
        Arc::make_mut(&mut incoming).sanitize();
        std::mem::swap(&mut self.active, &mut incoming);
        if let Some(idx) = current_idx {
            self.profiles[idx].payload = Some(incoming);
        }
        self.active_profile_id = target_id.clone();
        self.bump_revision();
        Ok(true)
    }

    pub fn delete_profile(&mut self, id: &ProfileId) -> Result<bool, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| &p.meta.id == id)
            .ok_or_else(|| "Profile not found.".to_owned())?;
        if self.profiles.len() <= 1 {
            return Err("Cannot delete the last remaining profile.".to_owned());
        }
        let deleting_active = self.active_profile_id == *id;
        let removed = self.profiles.remove(idx);

        if deleting_active {
            let next_idx = self
                .profiles
                .iter()
                .position(|p| p.meta.id.as_str() == MAIN_PROFILE_ID)
                .or_else(|| self.profiles.iter().position(|p| p.meta.is_admin))
                .unwrap_or(0);
            let mut incoming = self.profiles[next_idx]
                .payload
                .take()
                .unwrap_or_else(|| Arc::new(ProfilePayload::default()));
            Arc::make_mut(&mut incoming).sanitize();
            self.active = incoming;
            self.active_profile_id = self.profiles[next_idx].meta.id.clone();
            self.bump_revision();
        }

        if removed.meta.is_admin && !self.profiles.iter().any(|p| p.meta.is_admin) {
            if let Some(active) = self
                .profiles
                .iter_mut()
                .find(|p| p.meta.id == self.active_profile_id)
            {
                active.meta.is_admin = true;
            } else if let Some(first) = self.profiles.first_mut() {
                first.meta.is_admin = true;
            }
        }

        Ok(deleting_active)
    }

    pub fn clone_addons(
        &mut self,
        source_id: &ProfileId,
        target_id: &ProfileId,
        mode: CloneAddonsMode,
    ) -> Result<CloneAddonsResult, String> {
        if self.profiles.is_empty() {
            self.normalize_profiles();
        }
        if source_id == target_id {
            return Err("Source and target profiles must be different.".to_owned());
        }
        if self.profile_meta(source_id).is_none() {
            return Err("Source profile not found.".to_owned());
        }
        if self.profile_meta(target_id).is_none() {
            return Err("Target profile not found.".to_owned());
        }

        let source_addons = self
            .payload(source_id)
            .map(|payload| payload.addons.clone())
            .unwrap_or_default();

        let target_addons = &mut self
            .payload_mut(target_id)
            .ok_or_else(|| "Target profile not found.".to_owned())?
            .addons;

        let (mut copied, mut updated) = (0usize, 0usize);
        match mode {
            CloneAddonsMode::Merge => {
                for addon in source_addons {
                    if let Some(existing) = target_addons.iter_mut().find(|a| a.url == addon.url) {
                        *existing = addon;
                        updated += 1;
                    } else {
                        target_addons.push(addon);
                        copied += 1;
                    }
                }
            }
            CloneAddonsMode::Replace => {
                target_addons.clear();
                for addon in source_addons {
                    if let Some(existing) = target_addons.iter_mut().find(|a| a.url == addon.url) {
                        *existing = addon;
                    } else {
                        target_addons.push(addon);
                    }
                }
                copied = target_addons.len();
            }
        }

        Ok(CloneAddonsResult {
            copied,
            updated,
            total: target_addons.len(),
        })
    }
}
