//! A phone and a quest's server: joining downloads the quest, and finishing sends the team's
//! result to its leaderboard, from an outbox that waits for the phone to be online.

use std::time::Duration;

use laravel::http::client;
use laravel::model::{create, model, update};
use laravel::queue::job;
use url::Url;

use crate::models::{Checkpoint, Download, Quest, Run};
use crate::results::{self, Found, Placed, Submission};

/// A quest server's address: HTTPS, or, while developing, plain HTTP to this computer or another
/// on the same network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin(String);

impl Origin {
    pub fn parse(text: &str) -> Option<Self> {
        let url = Url::parse(text.trim()).ok()?;
        let local = match url.host() {
            Some(url::Host::Ipv4(address)) => address.is_loopback() || address.is_private(),
            Some(url::Host::Ipv6(address)) => address.is_loopback() || address.is_unique_local(),
            Some(url::Host::Domain(host)) => host == "localhost",
            None => false,
        };
        let allowed = url.scheme() == "https" || (cfg!(debug_assertions) && local && url.scheme() == "http");
        if !allowed || url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        Some(Self(url.origin().ascii_serialization()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `https://quest.example.com/join/PARK42`, as the quest's start line shows it.
    pub fn join_url(&self, code: &str) -> String {
        format!("{}/join/{code}", self.0)
    }
}

/// A quest's code, as someone typed it: `park42` is `PARK42`.
pub fn code(text: &str) -> Option<String> {
    let code = text.trim().to_uppercase();
    ((4..=12).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(code)
}

/// The server and code in a join link, scanned from a quest's start line:
/// `https://quest.example.com/join/PARK42`.
pub fn join_link(text: &str) -> Option<(Origin, String)> {
    let url = Url::parse(text.trim()).ok()?;
    let code = code(url.path().strip_prefix("/join/")?.trim_end_matches('/'))?;
    Some((Origin::parse(text)?, code))
}

/// Download the quest `code` from `origin`, to play here. A quest already here is just opened.
pub async fn download(origin: &Origin, code: &str) -> laravel::Result<Quest> {
    if let Some(quest) = Quest::by_code(code).await? {
        return if quest.origin.as_deref() == Some(origin.as_str()) {
            Ok(quest)
        } else {
            Err(laravel::Error::msg(format!(
                "There's already a quest {code} on this phone, from somewhere else."
            )))
        };
    }
    let response = client::get(format!("{}/api/quests/{code}", origin.as_str()))
        .timeout(Duration::from_secs(20))
        .await
        .map_err(|_| laravel::Error::msg("The quest's server couldn't be reached: are you online?"))?;
    if response.status() == 404 {
        return Err(laravel::Error::msg(format!(
            "There's no quest {code} there. Check the code?"
        )));
    }
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "The quest's server answered HTTP {}.",
            response.status()
        )));
    }
    let download: Download = response.json()?;
    let valid = code == download.code
        && !download.title.trim().is_empty()
        && !download.checkpoints.is_empty()
        && download.checkpoints.len() <= 100;
    if !valid {
        return Err(laravel::Error::msg(
            "The quest's server sent something that isn't a quest.",
        ));
    }

    laravel::db::transaction(async |_| {
        let quest = create!(Quest {
            code: download.code,
            title: download.title,
            intro: download.intro,
            minutes: download.minutes,
            origin: Some(origin.as_str().to_owned()),
        })
        .await?;
        for (position, checkpoint) in download.checkpoints.into_iter().enumerate() {
            create!(Checkpoint {
                quest_id: quest.id,
                position: i64::try_from(position).unwrap_or_default() + 1,
                title: checkpoint.title,
                clue: checkpoint.clue,
                kind: checkpoint.kind,
                answer_hash: checkpoint.answer_hash,
                latitude: checkpoint.latitude,
                longitude: checkpoint.longitude,
                points: checkpoint.points,
            })
            .await?;
        }
        Ok(quest)
    })
    .await
}

#[model(table = "result_outbox")]
struct Pending {
    id: i64,
    run_id: i64,
    origin: String,
    result: String,
}

/// Send the finished `run`'s result to its quest's leaderboard: straight onto it, for a quest made
/// here; otherwise into the outbox, which sends it to the quest's server when it can.
pub async fn submit(quest: &Quest, run: &mut Run) -> laravel::Result<()> {
    if run.submission_key.is_none() {
        update!(run {
            submission_key: Some(laravel::str::uuid().to_string())
        })
        .await?;
    }
    let submission = submission(quest, run).await?;
    let Some(origin) = &quest.origin else {
        if let Ok(placed) = results::accept(submission).await? {
            update!(run {
                rank: Some(placed.rank)
            })
            .await?;
        }
        return Ok(());
    };

    let pending = laravel::db::transaction(async |_| {
        Pending::query().filter(Pending::run_id.eq(run.id)).delete().await?;
        create!(Pending {
            run_id: run.id,
            origin: origin.clone(),
            result: serde_json::to_string(&submission)?
        })
        .await
    })
    .await?;
    if let Err(error) = (SendResult { id: pending.id }).dispatch().await {
        tracing::warn!(%error, "the result is saved, but couldn't be queued to send");
    }
    Ok(())
}

async fn submission(quest: &Quest, run: &Run) -> laravel::Result<Submission> {
    let checkpoints = quest.checkpoints().await?;
    let found = run
        .finds()
        .await?
        .into_iter()
        .filter_map(|find| {
            let checkpoint = checkpoints
                .iter()
                .find(|checkpoint| checkpoint.id == find.checkpoint_id)?;
            Some(Found {
                position: checkpoint.position,
                answer: find.answer,
            })
        })
        .collect();
    let end = run.finished_at.unwrap_or_else(|| laravel::now().timestamp());
    Ok(Submission {
        code: quest.code.clone(),
        submission_key: run.submission_key.clone().unwrap_or_default(),
        team: run.team.clone(),
        seconds: (end.as_second() - run.started_at.as_second()).max(0),
        found,
    })
}

/// Whether `run`'s result is still waiting to be sent.
pub async fn is_waiting(run: &Run) -> laravel::Result<bool> {
    Ok(Pending::query().filter(Pending::run_id.eq(run.id)).count().await? > 0)
}

/// How many results are waiting to be sent.
pub async fn waiting() -> laravel::Result<u64> {
    Pending::query().count().await
}

/// Queue every waiting result to be sent again: the outbox's retry button.
pub async fn retry() -> laravel::Result<()> {
    for pending in Pending::query().get().await? {
        if let Err(error) = (SendResult { id: pending.id }).dispatch().await {
            tracing::warn!(%error, "a waiting result couldn't be queued to send");
        }
    }
    Ok(())
}

/// Send the waiting results now, as the phone is back online. Each has a queued retry too, which
/// finds it gone once it's sent; one that can't go yet waits for its retry. (Queueing them again
/// instead would add a retry each time the phone came online.)
pub async fn send_waiting() -> laravel::Result<()> {
    for pending in Pending::query().get().await? {
        if let Err(error) = send(pending.id).await {
            tracing::info!(%error, "results can't be sent yet: their retries will send them");
            when_online().await;
            break;
        }
    }
    Ok(())
}

/// Ask the phone for time in the background once it's online, to send what's waiting even if the
/// app is closed by then. Nothing on the web.
async fn when_online() {
    match laranative::background::when_online().await {
        Ok(()) | Err(laranative::Error::Unavailable) => {}
        Err(error) => tracing::warn!(%error, "couldn't ask for time in the background"),
    }
}

/// Send a waiting result, and retry until it's sent: for a week.
#[derive(laravel::queue::Queueable)]
pub struct SendResult {
    pub id: i64,
}

#[job(retry_for = 7.days(), backoff = [5.seconds(), 15.seconds(), 1.minutes()])]
impl SendResult {
    async fn handle(self) -> laravel::Result<()> {
        let sent = send(self.id).await;
        if sent.is_err() {
            when_online().await;
        }
        sent
    }
}

/// Send the waiting result `id`. It's gone from the outbox once its leaderboard says where it
/// placed.
pub async fn send(id: i64) -> laravel::Result<()> {
    let Some(pending) = Pending::find(id).await? else {
        return Ok(());
    };
    let submission: Submission = serde_json::from_str(&pending.result)?;
    let response = client::post(format!("{}/api/results", pending.origin))
        .timeout(Duration::from_secs(20))
        .json(&submission)
        .await?;
    if !response.successful() {
        return Err(laravel::Error::msg(format!(
            "The leaderboard answered HTTP {}",
            response.status()
        )));
    }
    let placed: Placed = response.json()?;
    if placed.submission_key != submission.submission_key {
        return Err(laravel::Error::msg("The leaderboard answered for another result"));
    }
    if let Some(mut run) = Run::find(pending.run_id).await? {
        update!(run {
            rank: Some(placed.rank)
        })
        .await?;
    }
    pending.delete().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_links_name_a_server_and_a_code() {
        let (origin, code) = join_link("https://quest.example.com/join/park42").unwrap();
        assert_eq!(origin.as_str(), "https://quest.example.com");
        assert_eq!(code, "PARK42");
        assert_eq!(origin.join_url(&code), "https://quest.example.com/join/PARK42");

        assert!(join_link("https://quest.example.com/quests/PARK42").is_none());
        assert!(join_link("https://quest.example.com/join/../../x").is_none());
        assert!(join_link("ftp://quest.example.com/join/PARK42").is_none());
        assert!(join_link("https://someone@quest.example.com/join/PARK42").is_none());
        assert!(join_link("QUEST PARK42 7KX2Q9MBT4").is_none());
    }

    #[test]
    fn plain_http_is_only_for_this_network_while_developing() {
        assert_eq!(
            Origin::parse("http://192.168.1.20:8000").is_some(),
            cfg!(debug_assertions)
        );
        assert!(Origin::parse("http://quest.example.com").is_none());
    }
}
