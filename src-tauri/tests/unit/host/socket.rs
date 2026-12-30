//! The connection as another device sees it, over a real socket.

use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error, Message as Frame};
use tokio_tungstenite::{client_async, WebSocketStream};

use axum::http::HeaderName;

use super::*;

type Client = WebSocketStream<tokio::net::TcpStream>;

/// Refuses model changes, and answers a dictation once its audio ends.
#[derive(Clone)]
struct Stub(Arc<watch::Sender<u64>>);

impl Transcriber for Stub {
    fn changes(&self) -> watch::Receiver<u64> {
        self.0.subscribe()
    }

    fn snapshot(&self) -> LibraryState {
        LibraryState {
            selected: None,
            models: Vec::new(),
            downloads: Vec::new(),
        }
    }

    fn report(&self, _: String) {}

    fn change_model(&self, _: &str, _: ModelAction) -> Result<(), String> {
        Err("refused".to_string())
    }

    async fn transcribe(
        &self,
        audio: Arc<Audio>,
        _: Hints,
        mut on_partial: impl FnMut(String, String) + Send + 'static,
    ) -> Option<Result<Outcome, String>> {
        for (settled, open) in [("One", "to"), ("One two", ""), ("Won", "")] {
            on_partial(settled.into(), open.into());
        }
        while audio.since_end().is_zero() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Some(Err("failed".to_string()))
    }
}

async fn connect_with(
    expected: Option<&str>,
    headers: &[(HeaderName, &str)],
    stop: &CancellationToken,
) -> Result<Client, Error> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = router(
        expected.map(str::to_string),
        Stub(Arc::default()),
        stop.clone(),
    );
    tokio::spawn(async move { axum::serve(listener, router).await });

    let mut request = format!("ws://{address}{PATH}").into_client_request()?;
    for (name, value) in headers {
        request
            .headers_mut()
            .insert(name.clone(), value.parse().unwrap());
    }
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
async fn a_wrong_key_and_any_web_page_are_turned_away() {
    let wrong_key = [(header::AUTHORIZATION, "Bearer guess")];
    let web_page = [(header::ORIGIN, "https://example.com")];
    for (expected, headers, status) in [
        (Some("secret"), &wrong_key, StatusCode::UNAUTHORIZED),
        (None, &web_page, StatusCode::FORBIDDEN),
    ] {
        let Err(Error::Http(response)) =
            connect_with(expected, headers, &CancellationToken::new()).await
        else {
            panic!("the connection was let in");
        };
        assert_eq!(response.status(), status);
    }
    let anyone = connect_with(None, &[], &CancellationToken::new()).await;
    assert!(anyone.is_ok(), "no key is asked for");
}

#[tokio::test]
async fn a_device_is_greeted_answered_and_let_go_when_sharing_stops() {
    let stop = CancellationToken::new();
    let mut client = connect_with(
        Some("secret"),
        &[(header::AUTHORIZATION, "Bearer secret")],
        &stop,
    )
    .await
    .unwrap();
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

    send_json(
        &mut client,
        r#"{"type":"start","id":7,"language":null,"live":true}"#,
    )
    .await;
    send_json(&mut client, r#"{"type":"finish","id":7}"#).await;
    // Only what is new, unless the text started over.
    for (kept, new, open) in [(0, "One", "to"), (3, " two", ""), (0, "Won", "")] {
        let partial = ServerMessage::Partial {
            id: 7,
            kept,
            committed: new.into(),
            tentative: open.into(),
        };
        assert_eq!(next(&mut client).await, partial);
    }
    assert!(matches!(
        next(&mut client).await,
        ServerMessage::DictationFailed { id: 7, .. }
    ));

    stop.cancel();
    while let Some(Ok(_)) = client.next().await {}
}

#[tokio::test]
async fn starting_an_id_again_gives_up_on_its_first_dictation() {
    let (outbox, _answers) = mpsc::unbounded_channel();
    let mut connection = Connection::new(Stub(Arc::default()), outbox);
    connection.start(8, Hints::default(), true);
    let first = Arc::clone(&connection.dictations[&8].audio);
    connection.start(8, Hints::default(), true);
    assert!(first.cancelled(), "it would hold the engine for good");
}
