use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// The website: what it lets anyone do, and organiser mode there. (In the app, organiser mode
/// opens with the phone owner's face or fingerprint instead.)
#[derive(Clone, Section)]
pub struct Website {
    /// What organisers type to open organiser mode: making quests, their answer keys and the codes
    /// to print.
    #[env("QUEST_ORGANISER_KEY")]
    pub organiser_key: Option<String>,
    /// Whether the website is open: quests played in the browser, and organiser mode without a key
    /// when there's none. While developing it is; once deployed (`APP_ENV=production`) it isn't,
    /// and has only the quests' join pages and leaderboards, and organiser mode with its key.
    #[env("QUEST_OPEN_WEBSITE")]
    pub open: Option<bool>,
}

impl Website {
    pub fn is_open(&self) -> bool {
        self.open.unwrap_or_else(|| !laravel::config().app.env.is_production())
    }
}
