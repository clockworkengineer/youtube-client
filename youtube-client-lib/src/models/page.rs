//! # Generic Pagination Container

/// A single page of items returned by a paginated API query.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Page<T> {
    /// The items contained in the current page.
    pub items: Vec<T>,
    /// Opaque token used to request the subsequent page, or `None` if this is the last page.
    pub next_page_token: Option<String>,
}

impl<T> Page<T> {
    /// Create a new `Page` from items and an optional continuation token.
    pub fn new(items: Vec<T>, next_page_token: Option<String>) -> Self {
        Self {
            items,
            next_page_token,
        }
    }

    /// Check if there are more pages available after this one.
    pub fn has_more(&self) -> bool {
        self.next_page_token.is_some()
    }

    /// Number of items on the current page.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Check whether the current page contains no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Paginate an in-memory slice using synthetic `"offset_<N>"` continuation tokens.
pub fn paginate_slice<T: Clone>(all: &[T], max_results: u32, page_token: Option<&str>) -> Page<T> {
    let offset: usize = page_token
        .and_then(|t| t.strip_prefix("offset_"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let end = (offset + max_results as usize).min(all.len());
    let items = if offset < all.len() {
        all[offset..end].to_vec()
    } else {
        Vec::new()
    };
    let next_token = if end < all.len() {
        Some(format!("offset_{end}"))
    } else {
        None
    };
    Page::new(items, next_token)
}

/// Convert any paginated async closure `(Option<String>) -> Result<Page<T>>` into a pinned [`crate::client::BoxStream`].
pub fn paginate_stream<'a, T, F, Fut>(
    fetch_page: F,
) -> crate::client::BoxStream<'a, crate::error::Result<T>>
where
    T: Send + 'a,
    F: Fn(Option<String>) -> Fut + Send + 'a,
    Fut: std::future::Future<Output = crate::error::Result<Page<T>>> + Send + 'a,
{
    Box::pin(async_stream::try_stream! {
        let mut page_token: Option<String> = None;
        loop {
            let page = fetch_page(page_token.clone()).await?;
            for item in page.items {
                yield item;
            }
            match page.next_page_token {
                Some(token) if !token.is_empty() => page_token = Some(token),
                _ => break,
            }
        }
    })
}
