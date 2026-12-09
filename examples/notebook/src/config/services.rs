use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// The notebook's server: the key phones sync with. Without one, its API is shut.
#[derive(Clone, Section)]
pub struct Notebook {
    #[env("NOTEBOOK_KEY")]
    pub key: Option<String>,
}
