pub mod channel_details;
pub mod comment;
pub mod page;
pub mod playlist;
pub mod rating;
pub mod search_filter;
pub mod subscription;
pub mod video;
pub mod video_details;

pub use channel_details::ChannelDetails;
pub use comment::Comment;
pub use page::{Page, paginate_slice, paginate_stream};
pub use playlist::Playlist;
pub use rating::Rating;
pub use search_filter::{DurationFilter, SearchFilter, SearchOrder, SearchType};
pub use subscription::Subscription;
pub use video::{LiveBroadcastStatus, Video};
pub use video_details::VideoDetails;

/// Polymorphic search result entity covering videos, channels, and playlists.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "entity_type", rename_all = "lowercase")]
pub enum SearchResultItem {
    Video(Video),
    Channel(Subscription),
    Playlist(Playlist),
}
