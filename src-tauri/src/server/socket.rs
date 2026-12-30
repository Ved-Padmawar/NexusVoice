//! Opening a connection to a server.

use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{header, StatusCode, Url};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::WebSocketStream;

use super::protocol::{ServerMessage, PATH, PROTOCOL_VERSION};

pub type Socket = WebSocketStream<reqwest::Upgraded>;

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

const UNREACHABLE: &str =
    "Couldn't reach that computer. Check that NexusVoice is open there and sharing is on.";
const NOT_A_SERVER: &str = "That address isn't a NexusVoice server.";

/// Connect to the server at `address` and hear its hello. Returns what its
/// computer is called with the socket; errors are fit to show.
pub async fn open(address: &str, api_key: Option<&str>) -> Result<(Socket, String), String> {
    let url = endpoint(address)?;
    timeout(OPEN_TIMEOUT, async {
        let mut socket = upgrade(url, api_key).await?;
        let name = greeting(&mut socket).await?;
        Ok((socket, name))
    })
    .await
    .map_err(|_| UNREACHABLE.to_string())?
}

/// Where the server listens, from the address as the user typed it.
fn endpoint(address: &str) -> Result<Url, String> {
    let address = address.trim();
    let address = if address.contains("://") {
        address.to_string()
    } else {
        format!("http://{address}")
    };
    let mut url = Url::parse(&address)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or("Enter an address like http://192.168.1.20:7870.")?;
    let path = format!("{}{PATH}", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}

/// Through `reqwest`, which brings the app's TLS setup and proxy settings.
async fn upgrade(url: Url, api_key: Option<&str>) -> Result<Socket, String> {
    let unreachable = |e: reqwest::Error| {
        log::info!("could not reach the server: {}", e.without_url());
        UNREACHABLE.to_string()
    };
    // HTTP/2 has no upgrade.
    let client = reqwest::Client::builder()
        .http1_only()
        .build()
        .map_err(unreachable)?;
    let mut request = client.get(url);
    if let Some(key) = api_key {
        request = request.bearer_auth(key);
    }
    let response = request
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, generate_key())
        .send()
        .await
        .map_err(unreachable)?;
    match response.status() {
        StatusCode::SWITCHING_PROTOCOLS => {}
        StatusCode::UNAUTHORIZED if api_key.is_none() => {
            return Err("That computer asks for an API key.".into())
        }
        StatusCode::UNAUTHORIZED => {
            return Err("That computer didn't accept the API key. Copy it from there again.".into())
        }
        // A tunnel or proxy answers for a server that is off.
        status if status.is_server_error() => return Err(UNREACHABLE.into()),
        _ => return Err(NOT_A_SERVER.into()),
    }
    let upgraded = response.upgrade().await.map_err(unreachable)?;
    Ok(WebSocketStream::from_raw_socket(upgraded, Role::Client, None).await)
}

async fn greeting(socket: &mut Socket) -> Result<String, String> {
    let Some(Ok(Frame::Text(json))) = socket.next().await else {
        return Err(NOT_A_SERVER.into());
    };
    match serde_json::from_str(&json) {
        Ok(ServerMessage::Hello {
            protocol,
            version,
            name,
        }) if protocol == PROTOCOL_VERSION => {
            log::info!("the server at the other end is version {version}");
            Ok(name)
        }
        Ok(ServerMessage::Hello { version, .. }) => Err(format!(
            "The server is on version {version}, which this app can't talk to. Update both."
        )),
        _ => Err(NOT_A_SERVER.into()),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/server/socket.rs"]
mod tests;
