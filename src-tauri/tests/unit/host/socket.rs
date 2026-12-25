//! The connection as another device sees it, over a real socket.

use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{client_async, WebSocketStream};

use super::*;

type Client = WebSocketStream<tokio::net::TcpStream>;

/// Refuses model changes, and answers a dictation once its audio ends.
#[derive(Clone)]
struct Stub(Arc<watch::Sender<u64>>);

impl Transcriber for Stub {
    fn changes(&self) -> watch::Receiver<u64> {
        self.0.subscribe()
    }

    fn snapshot(&self) -> ServerState {
        ServerState {
            selected: None,
            models: Vec::new(),
            downloads: Vec::new(),
        }
    }

    fn change_model(&self, _: &str, _: ModelAction) -> Result<(), String> {
        Err("refused".to_string())
    }

    async fn transcribe(
        &self,
        audio: Arc<Audio>,
        _: Option<String>,
        _: impl FnMut(String, String) + Send + 'static,
    ) -> Option<Result<Outcome, String>> {
        let _ = tokio::task::spawn_blocking(move || audio.next(0, |_| false, || false)).await;
        Some(Err("failed".to_string()))
    }
}

async fn connect_with(key: &str, stop: &CancellationToken) -> Result<Client, Error> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = router("secret".into(), Stub(Arc::default()), stop.clone());
    tokio::spawn(async move { axum::serve(listener, router).await });

    let mut request = format!("ws://{address}{PATH}").into_client_request()?;
    let bearer = format!("Bearer {key}").parse().unwrap();
    request.headers_mut().insert(header::AUTHORIZATION, bearer);
    let stream = tokio::net::TcpStream::connect(address).await.unwrap();
    Ok(client_async(request, stream).await?.0)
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
    let Err(Error::Http(response)) = connect_with("guess", &CancellationToken::new()).await else {
        panic!("the connection was let in");
    };
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_device_is_greeted_answered_and_let_go_when_sharing_stops() {
    let stop = CancellationToken::new();
    let mut client = connect_with("secret", &stop).await.unwrap();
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
        r#"{"type":"model","id":3,"model":"tiny","action":"select"}"#,
    )
    .await;
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::Refused { id: 3, .. }
    ));

    send_json(&mut client, r#"{"type":"start","id":7,"language":null}"#).await;
    send_json(&mut client, r#"{"type":"finish","id":7}"#).await;
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::DictationFailed { id: 7, .. }
    ));

    stop.cancel();
    while let Some(Ok(_)) = client.next().await {}
}
