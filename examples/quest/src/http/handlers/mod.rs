pub mod api;
pub mod checkpoints;
pub mod home;
pub mod organiser;
pub mod quests;
pub mod settings;

use laravel::session::Session;

/// Say how a native call went, as the page's status line: a native call that fails (no
/// permission, no camera, not in the app) is something to tell the team, not an error page.
pub fn tell(session: &Session, result: Result<impl Sized, laranative::Error>, done: &str) {
    match result {
        Ok(_) => {
            if !done.is_empty() {
                session.flash("status", done);
            }
        }
        Err(laranative::Error::Unavailable) => session.flash("status", "That needs the phone: open Quest in the app."),
        Err(error) => session.flash("status", error.to_string()),
    }
}

/// A buzz the team feels: when a phone has none, or on the web, nothing.
pub async fn buzz(feedback: laranative::haptics::Feedback) {
    let _ = laranative::haptics::feedback(feedback).await;
}

/// What the camera and microphone are asked for, so their answers find their way back: the run
/// and the checkpoint, as `find-12-3`.
pub fn capture_id(run: i64, checkpoint: i64) -> String {
    format!("find-{run}-{checkpoint}")
}

/// The run and checkpoint a native event's `id` names.
pub fn captured(id: Option<&str>) -> Option<(i64, i64)> {
    let (run, checkpoint) = id?.strip_prefix("find-")?.split_once('-')?;
    Some((run.parse().ok()?, checkpoint.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_find_their_way_back() {
        assert_eq!(captured(Some(&capture_id(12, 3))), Some((12, 3)));
        assert_eq!(captured(Some("find-12")), None);
        assert_eq!(captured(Some("photo-1")), None);
        assert_eq!(captured(None), None);
    }
}
