use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{connect, is_absent, Listener};

#[tokio::test]
async fn commands_reach_the_app_one_after_another_and_know_when_it_is_gone() {
    let identifier = format!("nexusvoice-test-{}", std::process::id());
    assert!(is_absent(&connect(&identifier).await.err().unwrap()));

    let mut listener = Listener::new(&identifier).unwrap();
    for _ in 0..2 {
        let mut command = connect(&identifier).await.unwrap();
        let mut app = listener.accept().await.unwrap();
        command.write_all(b"hi").await.unwrap();
        let mut heard = [0; 2];
        app.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"hi");
    }

    drop(listener);
    assert!(is_absent(&connect(&identifier).await.err().unwrap()));
    // On Linux the socket of the app before is still there.
    drop(Listener::new(&identifier).unwrap());
}
