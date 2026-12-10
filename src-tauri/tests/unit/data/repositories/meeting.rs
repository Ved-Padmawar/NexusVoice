use super::{MeetingRepository, NewMeeting};
use crate::data::connection::init_database;
use crate::data::rows::meeting::{MeetingSegment, MeetingSource, MeetingStatus};
use sqlx::sqlite::SqlitePoolOptions;

async fn repo() -> MeetingRepository {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("pool");
    init_database(&pool).await.expect("migrations");
    MeetingRepository::new(pool)
}

fn line(speaker: i64, start_ms: i64, text: &str) -> MeetingSegment {
    MeetingSegment {
        speaker,
        start_ms,
        end_ms: start_ms + 500,
        text: text.to_string(),
    }
}

#[tokio::test]
async fn processing_again_replaces_the_lines_and_names_and_deleting_takes_them_all() {
    let repo = repo().await;
    let id = repo
        .create(NewMeeting {
            title: "Weekly".to_string(),
            source: MeetingSource::Live,
            status: MeetingStatus::Queued,
            duration_ms: 5_000,
            audio_file: Some("1.wav".to_string()),
        })
        .await
        .unwrap()
        .id;
    repo.complete(
        id,
        &[line(1, 0, "Hi."), line(2, 600, "Hello.")],
        Some("Notes"),
        None,
    )
    .await
    .unwrap();

    // Only a speaker the meeting has can be named; an empty name clears it.
    assert!(repo.rename_speaker(id, 2, "Sam").await.unwrap());
    assert!(!repo.rename_speaker(id, 3, "Nobody").await.unwrap());
    assert_eq!(repo.speaker_names(id).await.unwrap().len(), 1);
    assert!(repo.rename_speaker(id, 2, "").await.unwrap());
    assert_eq!(repo.speaker_names(id).await.unwrap(), []);
    assert!(repo.list().await.unwrap()[0].has_transcript);

    // A rerun labels differently, so the old names must not carry over.
    repo.complete(id, &[line(1, 0, "Hi again.")], None, Some("1.wav"))
        .await
        .unwrap();
    assert_eq!(repo.speaker_names(id).await.unwrap().len(), 0);
    assert_eq!(repo.segments(id).await.unwrap().len(), 1);
    let meeting = repo.get(id).await.unwrap().unwrap();
    assert_eq!(meeting.summary, None);
    assert_eq!(meeting.audio_file.as_deref(), Some("1.wav"));

    assert_eq!(
        repo.delete(id).await.unwrap(),
        Some(Some("1.wav".to_string()))
    );
    assert_eq!(repo.segments(id).await.unwrap().len(), 0);
}
