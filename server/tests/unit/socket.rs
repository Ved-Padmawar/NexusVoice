//! The connection as a client sees it, over a real socket with no model loaded.

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

use super::*;
use crate::settings::Settings;

type Client = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_with(key: &str) -> Result<(Client, tempfile::TempDir), Error> {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings::open(dir.path()).unwrap();
    let library = Library::open(dir.path().to_path_buf(), settings).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router("secret".into(), library)).await });

    let mut request = format!("ws://{address}{PATH}").into_client_request()?;
    let bearer = format!("Bearer {key}").parse().unwrap();
    request.headers_mut().insert(header::AUTHORIZATION, bearer);
    Ok((connect_async(request).await?.0, dir))
}

async fn next(client: &mut Client) -> ServerMessage {
    loop {
        if let Frame::Text(json) = client.next().await.unwrap().unwrap() {
            return serde_json::from_str(&json).unwrap();
        }
    }
}

async fn send_json(client: &mut Client, json: &str) {
    client.send(Frame::text(json)).await.unwrap();
}

#[tokio::test]
async fn a_wrong_key_is_turned_away() {
    let Err(Error::Http(response)) = connect_with("guess").await else {
        panic!("the connection was let in");
    };
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_client_is_greeted_and_every_request_is_answered() {
    let (mut client, _dir) = connect_with("secret").await.unwrap();
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::Hello {
            protocol: PROTOCOL_VERSION,
            ..
        }
    ));
    assert!(matches!(next(&mut client).await, ServerMessage::State(_)));

    send_json(
        &mut client,
        r#"{"type":"model","id":3,"model":"no-such-model","action":"select"}"#,
    )
    .await;
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::Refused { id: 3, .. }
    ));

    send_json(&mut client, r#"{"type":"start","id":7,"language":null}"#).await;
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::DictationFailed { id: 7, .. }
    ));
}
