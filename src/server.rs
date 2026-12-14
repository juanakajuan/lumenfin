use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::{io::Read, time::Duration};
use url::Url;

pub const LOCAL: &str = "http://127.0.0.1:11470/";
const UNAVAILABLE: &str = "Start Stremio Service on port 11470 and try again.";

#[derive(Deserialize, Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
struct Cast<'a> {
    source: &'a Url,
    time: u64,
}
fn client() -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| UNAVAILABLE.into())
}

pub fn devices() -> Result<Vec<Device>, String> {
    let response = client()?
        .get(format!("{LOCAL}casting"))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| UNAVAILABLE)?;
    serde_json::from_reader(response.take(256 * 1024))
        .map_err(|_| "Invalid casting device list.".into())
}

pub fn cast(device: &Device, url: &Url) -> Result<(), String> {
    send(LOCAL, device, url)
}

fn send(server: &str, device: &Device, url: &Url) -> Result<(), String> {
    if matches!(device.id.as_str(), "" | "." | "..") || !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid casting device or URL.".into());
    }
    let mut endpoint = Url::parse(server).map_err(|_| UNAVAILABLE)?;
    endpoint
        .path_segments_mut()
        .map_err(|_| UNAVAILABLE)?
        .extend(["casting", &device.id, "player"]);
    let body = serde_json::to_vec(&Cast {
        source: url,
        time: 0,
    })
    .map_err(|_| "Cannot prepare cast.")?;
    let response = client()?
        .post(endpoint)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .map_err(|_| UNAVAILABLE)?;
    if !response.status().is_success() {
        return Err("Device rejected the stream.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    #[test]
    fn sends_to_the_selected_device() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut path = String::new();
            reader.read_line(&mut path).unwrap();
            assert_eq!(path, "POST /casting/living%20room/player HTTP/1.1\r\n");
            let mut len = 0;
            for header in reader.by_ref().lines() {
                let header = header.unwrap().to_lowercase();
                if header.is_empty() {
                    break;
                }
                if let Some(value) = header.strip_prefix("content-length: ") {
                    len = value.parse().unwrap()
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                serde_json::json!({"source":"https://example.org/demo.mp4","time":0})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        send(
            &base,
            &Device {
                id: "living room".into(),
                name: "TV".into(),
            },
            &Url::parse("https://example.org/demo.mp4").unwrap(),
        )
        .unwrap();
        task.join().unwrap();
    }
}
