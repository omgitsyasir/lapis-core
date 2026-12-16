use chrono::Utc;
use lapis_domain::{GameSourceKind, TransferJob, TransferKind};

use super::job_folders;
use super::{retired_dir, staging_dir};

fn job(destination: Option<&str>) -> TransferJob {
    let mut job = TransferJob::new(
        TransferKind::ServerDownload,
        GameSourceKind::Local,
        "Game",
        Utc::now(),
    );
    job.destination = destination.map(str::to_owned);
    job
}

#[test]
fn job_folders_names_staging_and_retired_beside_the_destination() {
    let dest = std::env::temp_dir().join("games").join("one");
    let job = job(dest.to_str());
    assert_eq!(
        job_folders(&job),
        vec![staging_dir(&dest, job.id), retired_dir(&dest, job.id)]
    );
}

#[test]
fn job_folders_is_empty_without_a_destination() {
    assert!(job_folders(&job(None)).is_empty());
    assert!(job_folders(&job(Some(""))).is_empty());
}
