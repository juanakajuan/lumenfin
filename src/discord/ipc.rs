use super::ClientId;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{self, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

pub const ENV_IPC_SOCKET: &str = "LUMENFIN_DISCORD_IPC_SOCKET";

const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub(super) const IPC_IO_TIMEOUT: Duration = Duration::from_secs(2);
pub(super) const SHUTDOWN_IO_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_CONTROL_FRAMES_PER_WAIT: usize = 8;
const CLOSE_CODE_INVALID_CLIENT_ID: i64 = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Opcode {
    Handshake = 0,
    Frame = 1,
    Close = 2,
    Ping = 3,
    Pong = 4,
}

impl Opcode {
    fn from_u32(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Handshake),
            1 => Some(Self::Frame),
            2 => Some(Self::Close),
            3 => Some(Self::Ping),
            4 => Some(Self::Pong),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(super) enum FrameReadError {
    Io,
    UnknownOpcode(u32),
    TooLarge(usize),
}

pub(super) fn write_frame(
    stream: &mut impl Write,
    opcode: Opcode,
    payload: &[u8],
) -> io::Result<()> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Discord IPC frame exceeds maximum payload size",
        ));
    }
    let mut header = [0u8; 8];
    header[..4].copy_from_slice(&(opcode as u32).to_le_bytes());
    header[4..8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(payload)?;
    stream.flush()
}

fn read_frame_from_header(
    stream: &mut impl Read,
    header: [u8; 8],
) -> Result<(Opcode, Vec<u8>), FrameReadError> {
    let opcode_raw = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let opcode = Opcode::from_u32(opcode_raw).ok_or(FrameReadError::UnknownOpcode(opcode_raw))?;
    if length > MAX_FRAME_BYTES {
        return Err(FrameReadError::TooLarge(length));
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        stream
            .read_exact(&mut body)
            .map_err(|_| FrameReadError::Io)?;
    }
    Ok((opcode, body))
}

pub(super) fn read_frame(stream: &mut impl Read) -> Result<(Opcode, Vec<u8>), FrameReadError> {
    let mut header = [0u8; 8];
    stream
        .read_exact(&mut header)
        .map_err(|_| FrameReadError::Io)?;
    read_frame_from_header(stream, header)
}

pub(super) fn socket_candidates(env_socket: Option<&str>, base_dirs: &[PathBuf]) -> Vec<PathBuf> {
    if let Some(explicit) = env_socket.map(str::trim).filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(explicit)];
    }
    const SUBDIRS: [&str; 4] = [
        "",
        "app/com.discordapp.Discord",
        "snap.discord",
        ".flatpak/com.discordapp.Discord/xdg-run",
    ];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for base in base_dirs {
        if base.as_os_str().is_empty() {
            continue;
        }
        for sub in SUBDIRS {
            let dir = if sub.is_empty() {
                base.clone()
            } else {
                base.join(sub)
            };
            for slot in 0..=9 {
                let candidate = dir.join(format!("discord-ipc-{slot}"));
                if seen.insert(candidate.clone()) {
                    out.push(candidate);
                }
            }
        }
    }
    out
}

pub fn discover_socket_paths() -> Vec<PathBuf> {
    let env_socket = std::env::var(ENV_IPC_SOCKET).ok();
    if env_socket
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        return socket_candidates(env_socket.as_deref(), &[]);
    }
    let mut dirs = Vec::new();
    for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(val) = std::env::var_os(key)
            && !val.is_empty()
        {
            dirs.push(PathBuf::from(val));
        }
    }
    dirs.push(PathBuf::from("/tmp"));
    let mut dir_exists: std::collections::HashMap<PathBuf, bool> = std::collections::HashMap::new();
    socket_candidates(None, &dirs)
        .into_iter()
        .filter(|path| {
            path.parent().is_some_and(|parent| {
                *dir_exists
                    .entry(parent.to_path_buf())
                    .or_insert_with(|| parent.is_dir())
            })
        })
        .collect()
}

fn is_invalid_client_id_payload(value: &Value) -> bool {
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .or_else(|| value.pointer("/data/code").and_then(Value::as_i64));
    if code == Some(CLOSE_CODE_INVALID_CLIENT_ID) {
        return true;
    }
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/data/message").and_then(Value::as_str))
        .unwrap_or_default()
        .to_ascii_lowercase();
    message.contains("invalid client") || message.contains("client_id")
}

fn is_invalid_client_id_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .is_some_and(|v| is_invalid_client_id_payload(&v))
}

fn extract_error_message(value: &Value, fallback: &str) -> String {
    value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/data/message").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

pub(super) enum ConnectError {
    NotRunning,
    InvalidClientId,
    Protocol(String),
}

pub(super) enum SendError {
    InvalidClientId,
    Disconnected,
    Rejected(String),
}

pub(super) enum PollOutcome {
    Connected,
    Disconnected,
    InvalidClientId,
}

enum IncomingFrame {
    Data(Vec<u8>),
    WouldBlock,
    Closed(Vec<u8>),
    UnexpectedHandshake,
    ReadError(FrameReadError),
    WriteError,
    BudgetExhausted,
}

pub(super) struct IpcConnection {
    stream: UnixStream,
}

impl IpcConnection {
    pub(super) fn connect(paths: &[PathBuf], client_id: &ClientId) -> Result<Self, ConnectError> {
        let mut last_protocol_error = None;
        for path in paths {
            let Ok(mut stream) = UnixStream::connect(path) else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
            let handshake = json!({
                "v": 1,
                "client_id": client_id.as_str(),
            });
            let Ok(bytes) = serde_json::to_vec(&handshake) else {
                return Err(ConnectError::Protocol(
                    "Failed to serialize Discord IPC handshake.".into(),
                ));
            };
            if write_frame(&mut stream, Opcode::Handshake, &bytes).is_err() {
                continue;
            }
            match Self::finish_handshake(stream) {
                Ok(conn) => return Ok(conn),
                Err(ConnectError::InvalidClientId) => return Err(ConnectError::InvalidClientId),
                Err(ConnectError::Protocol(msg)) => last_protocol_error = Some(msg),
                Err(ConnectError::NotRunning) => {}
            }
        }
        match last_protocol_error {
            Some(msg) => Err(ConnectError::Protocol(msg)),
            None => Err(ConnectError::NotRunning),
        }
    }

    fn read_one_frame(
        &mut self,
        nonblocking: bool,
    ) -> Result<Option<(Opcode, Vec<u8>)>, FrameReadError> {
        if !nonblocking {
            return read_frame(&mut self.stream).map(Some);
        }
        if self.stream.set_nonblocking(true).is_err() {
            return Err(FrameReadError::Io);
        }
        let mut header = [0u8; 8];
        let read_res = loop {
            match self.stream.read(&mut header) {
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                other => break other,
            }
        };
        if self.stream.set_nonblocking(false).is_err() {
            return Err(FrameReadError::Io);
        }
        match read_res {
            Err(err) if err.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(_) | Ok(0) => Err(FrameReadError::Io),
            Ok(n) => {
                let _ = self.stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = self.stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                if n < 8 && self.stream.read_exact(&mut header[n..]).is_err() {
                    return Err(FrameReadError::Io);
                }
                read_frame_from_header(&mut self.stream, header).map(Some)
            }
        }
    }

    fn next_frame_handling_control(
        &mut self,
        nonblocking: bool,
        budget: &mut usize,
    ) -> IncomingFrame {
        while *budget > 0 {
            *budget -= 1;
            let frame = match self.read_one_frame(nonblocking) {
                Ok(Some(frame)) => frame,
                Ok(None) => return IncomingFrame::WouldBlock,
                Err(err) => return IncomingFrame::ReadError(err),
            };
            match frame {
                (Opcode::Ping, body) => {
                    if write_frame(&mut self.stream, Opcode::Pong, &body).is_err() {
                        return IncomingFrame::WriteError;
                    }
                }
                (Opcode::Pong, _) => {}
                (Opcode::Close, body) => return IncomingFrame::Closed(body),
                (Opcode::Handshake, _) => return IncomingFrame::UnexpectedHandshake,
                (Opcode::Frame, body) => return IncomingFrame::Data(body),
            }
        }
        IncomingFrame::BudgetExhausted
    }

    fn finish_handshake(stream: UnixStream) -> Result<Self, ConnectError> {
        let mut conn = Self { stream };
        let mut budget = MAX_CONTROL_FRAMES_PER_WAIT;
        match conn.next_frame_handling_control(false, &mut budget) {
            IncomingFrame::Data(body) => {
                let value = serde_json::from_slice::<Value>(&body).map_err(|_| {
                    ConnectError::Protocol("Discord returned invalid handshake JSON.".into())
                })?;
                match value.get("evt").and_then(Value::as_str) {
                    Some("READY") => Ok(conn),
                    Some("ERROR") => {
                        if is_invalid_client_id_payload(&value) {
                            Err(ConnectError::InvalidClientId)
                        } else {
                            Err(ConnectError::Protocol(extract_error_message(
                                &value,
                                "Discord IPC handshake error.",
                            )))
                        }
                    }
                    _ => Err(ConnectError::Protocol(
                        "Unexpected Discord IPC handshake response.".into(),
                    )),
                }
            }
            IncomingFrame::Closed(body) => {
                if let Ok(value) = serde_json::from_slice::<Value>(&body) {
                    if is_invalid_client_id_payload(&value) {
                        return Err(ConnectError::InvalidClientId);
                    }
                    return Err(ConnectError::Protocol(extract_error_message(
                        &value,
                        "Discord rejected the IPC handshake.",
                    )));
                }
                Err(ConnectError::Protocol(
                    "Discord closed the IPC handshake.".into(),
                ))
            }
            IncomingFrame::WriteError => Err(ConnectError::Protocol(
                "Failed to respond to Discord IPC ping.".into(),
            )),
            IncomingFrame::UnexpectedHandshake => Err(ConnectError::Protocol(
                "Unexpected Discord IPC handshake opcode.".into(),
            )),
            IncomingFrame::ReadError(FrameReadError::TooLarge(len)) => Err(ConnectError::Protocol(
                format!("Discord IPC handshake frame too large ({len} bytes)."),
            )),
            IncomingFrame::ReadError(FrameReadError::UnknownOpcode(op)) => Err(
                ConnectError::Protocol(format!("Discord IPC returned unknown opcode {op}.")),
            ),
            IncomingFrame::ReadError(FrameReadError::Io) => Err(ConnectError::Protocol(
                "Discord closed the IPC connection during handshake.".into(),
            )),
            IncomingFrame::BudgetExhausted | IncomingFrame::WouldBlock => Err(
                ConnectError::Protocol("Timed out waiting for Discord IPC READY response.".into()),
            ),
        }
    }

    pub(super) fn send_activity(
        &mut self,
        payload: &Value,
        expected_nonce: &str,
        io_timeout: Duration,
    ) -> Result<(), SendError> {
        let _ = self.stream.set_read_timeout(Some(io_timeout));
        let _ = self.stream.set_write_timeout(Some(io_timeout));
        let Ok(bytes) = serde_json::to_vec(payload) else {
            return Err(SendError::Rejected(
                "Failed to serialize Discord activity payload.".into(),
            ));
        };
        if write_frame(&mut self.stream, Opcode::Frame, &bytes).is_err() {
            return Err(SendError::Disconnected);
        }
        let mut budget = MAX_CONTROL_FRAMES_PER_WAIT;
        loop {
            match self.next_frame_handling_control(false, &mut budget) {
                IncomingFrame::Data(body) => {
                    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
                        return Err(SendError::Disconnected);
                    };
                    if value.get("evt").and_then(Value::as_str) == Some("ERROR") {
                        if is_invalid_client_id_payload(&value) {
                            return Err(SendError::InvalidClientId);
                        }
                        return Err(SendError::Rejected(extract_error_message(
                            &value,
                            "Discord rejected Rich Presence activity update.",
                        )));
                    }
                    let reply_nonce = value.get("nonce").and_then(Value::as_str);
                    if reply_nonce.is_some() && reply_nonce != Some(expected_nonce) {
                        continue;
                    }
                    if reply_nonce.is_none()
                        && value.get("cmd").and_then(Value::as_str) == Some("DISPATCH")
                    {
                        continue;
                    }
                    return Ok(());
                }
                IncomingFrame::Closed(body) => {
                    if is_invalid_client_id_bytes(&body) {
                        return Err(SendError::InvalidClientId);
                    }
                    return Err(SendError::Disconnected);
                }
                IncomingFrame::WouldBlock
                | IncomingFrame::UnexpectedHandshake
                | IncomingFrame::ReadError(_)
                | IncomingFrame::WriteError
                | IncomingFrame::BudgetExhausted => return Err(SendError::Disconnected),
            }
        }
    }

    pub(super) fn poll_incoming(&mut self) -> PollOutcome {
        let mut budget = MAX_CONTROL_FRAMES_PER_WAIT;
        loop {
            match self.next_frame_handling_control(true, &mut budget) {
                IncomingFrame::WouldBlock | IncomingFrame::BudgetExhausted => {
                    return PollOutcome::Connected;
                }
                IncomingFrame::Data(_) => {}
                IncomingFrame::Closed(body) => {
                    return if is_invalid_client_id_bytes(&body) {
                        PollOutcome::InvalidClientId
                    } else {
                        PollOutcome::Disconnected
                    };
                }
                IncomingFrame::UnexpectedHandshake
                | IncomingFrame::ReadError(_)
                | IncomingFrame::WriteError => return PollOutcome::Disconnected,
            }
        }
    }
}
