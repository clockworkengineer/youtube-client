use crate::Result;
use crate::models::Subscription;

/// Read-only subscription query operations (Interface Segregation Principle).
pub trait SubscriptionReader: Send + Sync {
    async fn list_subscriptions(&self, max_results: u32) -> Result<Vec<Subscription>>;
}

/// Subscription mutation operations (Interface Segregation Principle).
pub trait SubscriptionMutator: Send + Sync {
    async fn subscribe_to_channel(&self, channel_id: &str) -> Result<()>;
    async fn unsubscribe_from_channel(&self, subscription_id: &str) -> Result<()>;
}

/// Combined read + write subscription service trait.
pub trait SubscriptionService: SubscriptionReader + SubscriptionMutator {}

impl<T: SubscriptionReader + SubscriptionMutator> SubscriptionService for T {}
