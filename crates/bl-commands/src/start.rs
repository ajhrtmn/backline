//! What the start page shows of songs opened lately.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecentSong {
    /// The project's folder: what `song.open` takes.
    pub folder: String,
    pub title: String,
    /// The folder it's in, as it may be shown on screen.
    pub place: String,
    pub opened_ms: i64,
    pub tempo: f64,
    pub key: Option<String>,
    /// To the end of the last clip.
    pub seconds: f64,
    pub tracks: usize,
    /// Its folder isn't there now.
    pub missing: bool,
    /// Newest first.
    pub versions: Vec<RecentVersion>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecentVersion {
    pub id: String,
    pub name: String,
    pub saved_ms: i64,
}
