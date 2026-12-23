#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    pub author_name: String,
    pub author_thumbnail: String,
    pub text_display: String,
    pub published_at: String,
    pub like_count: u32,
    #[serde(default)]
    pub reply_count: u32,
    #[serde(default)]
    pub replies: Vec<Comment>,
}
