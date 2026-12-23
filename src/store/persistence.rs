use super::{
    history::{promote_completed_history_entries, validate_history_entries},
    model::Data,
};
use crate::profiles::ProfileId;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufReader, ErrorKind},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread,
};

pub(super) const FILE: &str = "profile.json";

fn directory() -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|base| base.join("lumenfin"))
        .ok_or_else(|| "Cannot find your local data folder.".to_owned())
}

pub(super) fn format_path_with_tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

pub fn display_path_with_tilde(path: &Path) -> String {
    format_path_with_tilde(path, dirs::home_dir().as_deref())
}

impl Data {
    pub fn load() -> Result<Self, String> {
        Self::read(&directory()?)
    }

    pub fn save(&self) -> Result<(), String> {
        self.write(&directory()?)
    }

    fn validate(&self) -> Result<(), String> {
        if self.profiles.is_empty() {
            return Err("The profile list cannot be empty.".into());
        }
        let mut seen = HashSet::new();
        let mut has_active = false;
        for profile in &self.profiles {
            ProfileId::parse(profile.meta.id.as_str())
                .map_err(|_| "The profile contains an invalid profile ID.")?;
            if !seen.insert(&profile.meta.id) {
                return Err("The profile contains duplicate profile IDs.".into());
            }
            if profile.meta.id == self.active_profile_id {
                has_active = true;
            }
            if let Some(pin_hash) = &profile.meta.pin_hash {
                pin_hash
                    .validate_format()
                    .map_err(|_| "The profile contains an invalid PIN hash.")?;
            }
        }
        if !has_active {
            return Err("The active profile does not exist.".into());
        }
        for payload in self.all_payloads() {
            validate_history_entries(&payload.history)?;
        }
        Ok(())
    }

    pub(super) fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Ok(metadata) if metadata.is_file() => {}
            _ => return Err("Cannot access your Lumenfin profile.".into()),
        }
        let file = File::open(path).map_err(|_| "Cannot open your Lumenfin profile.")?;
        let mut data: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| "Cannot read your profile. Check profile.json.")?;
        data.normalize_profiles();
        data.validate()?;
        for payload in data.all_payloads_mut() {
            promote_completed_history_entries(&mut payload.history);
        }
        Ok(data)
    }

    pub(super) fn write(&self, dir: &Path) -> Result<(), String> {
        self.validate()?;
        let private = "Cannot secure your Lumenfin data folder.";
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|_| private)?;
        let info = dir.symlink_metadata().map_err(|_| private)?;
        if !info.is_dir() {
            return Err(private.into());
        }
        if info.mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| private)?;
        }
        crate::media_id::write_json_atomic(&dir.join(FILE), self, false)
            .map_err(|_| "Cannot save your Lumenfin profile.".to_owned())
    }
}

struct ProfileSaverState {
    pending: Option<Data>,
    in_flight: bool,
    closed: bool,
    last_error: Option<String>,
}

struct ProfileSaverInner {
    state: Mutex<ProfileSaverState>,
    work_cv: Condvar,
    flush_cv: Condvar,
}

type SaveWriteFn = Box<dyn Fn(&Data) -> Result<(), String> + Send + Sync>;

pub struct ProfileSaver {
    inner: Arc<ProfileSaverInner>,
    worker: Option<thread::JoinHandle<()>>,
    fallback_write: SaveWriteFn,
    fallback_error: Box<dyn Fn(String) + Send + Sync>,
}

impl ProfileSaver {
    pub fn new(on_error: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self::with_writer(|data| data.save(), on_error)
    }

    pub(super) fn with_writer(
        write_fn: impl Fn(&Data) -> Result<(), String> + Send + Sync + 'static,
        on_error: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        let write_fn = Arc::new(write_fn);
        let on_error = Arc::new(on_error);
        let inner = Arc::new(ProfileSaverInner {
            state: Mutex::new(ProfileSaverState {
                pending: None,
                in_flight: false,
                closed: false,
                last_error: None,
            }),
            work_cv: Condvar::new(),
            flush_cv: Condvar::new(),
        });
        let worker_inner = Arc::clone(&inner);
        let worker_write = Arc::clone(&write_fn);
        let worker_error = Arc::clone(&on_error);
        let worker = thread::Builder::new()
            .name("lumenfin-profile-saver".to_owned())
            .spawn(move || {
                let mut state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    while state.pending.is_none() && !state.closed {
                        state = worker_inner
                            .work_cv
                            .wait(state)
                            .unwrap_or_else(|e| e.into_inner());
                    }
                    if let Some(data) = state.pending.take() {
                        state.in_flight = true;
                        drop(state);
                        let err_msg = (worker_write)(&data).err();
                        state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.in_flight = false;
                        state.last_error = err_msg.clone();
                        worker_inner.flush_cv.notify_all();
                        if let Some(err) = err_msg {
                            drop(state);
                            (worker_error)(err);
                            state = worker_inner.state.lock().unwrap_or_else(|e| e.into_inner());
                        }
                    } else if state.closed {
                        break;
                    }
                }
            })
            .ok();
        Self {
            inner,
            worker,
            fallback_write: Box::new(move |data| (write_fn)(data)),
            fallback_error: Box::new(move |err| (on_error)(err)),
        }
    }

    pub fn enqueue(&self, data: Data) {
        if self.worker.is_none() {
            let err_msg = (self.fallback_write)(&data).err();
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.last_error = err_msg.clone();
            if let Some(err) = err_msg {
                drop(state);
                (self.fallback_error)(err);
            }
            return;
        }
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.pending = Some(data);
        self.inner.work_cv.notify_one();
    }

    pub fn flush(&self) -> Result<(), String> {
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        while state.pending.is_some() || state.in_flight {
            state = self
                .inner
                .flush_cv
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        match &state.last_error {
            Some(err) => Err(err.clone()),
            None => Ok(()),
        }
    }
}

impl Drop for ProfileSaver {
    fn drop(&mut self) {
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.closed = true;
            self.inner.work_cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
