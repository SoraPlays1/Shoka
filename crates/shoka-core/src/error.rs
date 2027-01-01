/// Everything that can go wrong, with a stable `code` the interface uses to pick a translated message.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not found")]
    NotFound,
    #[error("this book is copy-protected")]
    CopyProtected,
    #[error("this file is not a readable EPUB: {0}")]
    BadEpub(String),
    #[error("this file could not be read as an archive: {0}")]
    BadArchive(String),
    #[error("this is a RAR archive, not a CBZ file")]
    Rar,
    #[error("there are no pages in this file")]
    NoPages,
    #[error("this is a comic, not a book")]
    IsComic,
    #[error("this is a book, not a comic")]
    IsBook,
    #[error("a name is required")]
    EmptyName,
    #[error("that name is already used")]
    NameTaken,
    #[error("the engine has not been downloaded yet")]
    EngineMissing,
    #[error("the engine did not start: {0}")]
    EngineStart(String),
    #[error("a download did not match its checksum")]
    Checksum,
    #[error("the source reported a problem: {0}")]
    Source(String),
    #[error("{0} wants to check that a person is there")]
    SiteCheck(String),
    #[error("{0} refuses even after its check was passed")]
    SiteRefuses(String),
    #[error("this source has no list for that genre")]
    NoGenre,
    #[error("that folder already contains a Shoka library")]
    FolderInUse,
    #[error("no internet connection, or the site is not responding: {0}")]
    Network(String),
    #[error("AniList no longer accepts this sign-in")]
    AniListSignedOut,
    #[error("AniList asked for a pause of {0} seconds")]
    AniListBusy(u64),
    #[error("AniList could not do that: {0}")]
    AniList(String),
    #[error("another program is using the address Shoka needs for signing in: {0}")]
    AniListPort(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotFound => "not_found",
            Error::CopyProtected => "copy_protected",
            Error::BadEpub(_) => "bad_epub",
            Error::BadArchive(_) => "bad_archive",
            Error::Rar => "rar",
            Error::NoPages => "no_pages",
            Error::IsComic => "is_comic",
            Error::IsBook => "is_book",
            Error::EmptyName => "empty_name",
            Error::NameTaken => "name_taken",
            Error::EngineMissing => "engine_missing",
            Error::EngineStart(_) => "engine_start",
            Error::Checksum => "checksum",
            Error::Source(_) => "source",
            Error::SiteCheck(_) => "site_check",
            Error::SiteRefuses(_) => "site_refuses",
            Error::NoGenre => "no_genre",
            Error::FolderInUse => "folder_in_use",
            Error::Network(_) => "network",
            Error::AniListSignedOut => "anilist_signed_out",
            Error::AniListBusy(_) => "anilist_busy",
            Error::AniList(_) => "anilist",
            Error::AniListPort(_) => "anilist_port",
            Error::Io(_) => "io",
            Error::Db(_) => "db",
            Error::Other(_) => "other",
        }
    }
}

impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = s.serialize_struct("Error", 3)?;
        out.serialize_field("code", self.code())?;
        out.serialize_field("detail", &self.to_string())?;
        let site = if let Error::SiteCheck(site) = self { Some(site) } else { None };
        out.serialize_field("site", &site)?;
        out.end()
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Network(e.without_url().to_string())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::BadArchive(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
