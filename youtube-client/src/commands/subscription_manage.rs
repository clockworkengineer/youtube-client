use crate::commands::context::CliContext;
use std::path::PathBuf;
use youtube_client_lib::{SubscriptionFormatRegistry, SubscriptionImport};

pub async fn execute_subscribe(ctx: &CliContext, channel_id: String) -> anyhow::Result<()> {
    let client = ctx.get_client().await?;
    println!("Subscribing to channel {channel_id}...");
    client.subscribe_to_channel(&channel_id).await?;
    println!("✓ Successfully subscribed to channel {channel_id}!");
    Ok(())
}

pub async fn execute_unsubscribe(ctx: &CliContext, subscription_id: String) -> anyhow::Result<()> {
    let client = ctx.get_client().await?;
    println!("Unsubscribing from subscription {subscription_id}...");
    client.unsubscribe_from_channel(&subscription_id).await?;
    println!("✓ Successfully unsubscribed from subscription {subscription_id}!");
    Ok(())
}

fn resolve_registered_format(
    registry: &SubscriptionFormatRegistry,
    format: &str,
) -> anyhow::Result<std::sync::Arc<dyn youtube_client_lib::SubscriptionFormat>> {
    let fmt_lower = format.trim().to_ascii_lowercase();
    let canonical = match fmt_lower.as_str() {
        "opml" | "xml" => "opml",
        "csv" | "takeout" | "takeout_csv" => "csv",
        "json" | "newpipe" | "newpipe_json" => "json",
        "freetube" | "db" | "freetube_db" => "freetube",
        other => other,
    };
    registry.get_format(canonical).ok_or_else(|| {
        let supported = registry
            .formats()
            .iter()
            .map(|f| f.id())
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::anyhow!("Unsupported format '{fmt_lower}'. Supported formats: {supported}.")
    })
}

pub async fn execute_export_subscriptions(
    ctx: &CliContext,
    format: String,
    output: PathBuf,
) -> anyhow::Result<()> {
    let client = ctx.get_client().await?;
    println!("Fetching all subscriptions for export...");

    let all_subs = client.list_all_subscriptions(100).await?;
    let imports: Vec<SubscriptionImport> = all_subs.iter().map(SubscriptionImport::from).collect();

    let registry = SubscriptionFormatRegistry::with_defaults();
    let handler = resolve_registered_format(&registry, &format)?;
    let serialized = handler
        .serialize(&imports)
        .map_err(|e| anyhow::anyhow!(e))?;

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(&output, serialized)?;
    println!(
        "✓ Exported {} subscriptions ({}) to {}",
        imports.len(),
        handler.id(),
        output.display()
    );
    Ok(())
}

pub async fn execute_import_subscriptions(
    ctx: &CliContext,
    format: String,
    file: PathBuf,
) -> anyhow::Result<()> {
    let content = std::fs::read_to_string(&file)
        .map_err(|e| anyhow::anyhow!("Failed to read file '{}': {e}", file.display()))?;

    let registry = SubscriptionFormatRegistry::with_defaults();
    let fmt_lower = format.trim().to_ascii_lowercase();
    let imports = if fmt_lower == "auto" {
        registry
            .import_auto_detect(&content, Some(&file))
            .map_err(|e| anyhow::anyhow!(e))?
    } else {
        let handler = resolve_registered_format(&registry, &fmt_lower)?;
        handler.parse(&content).map_err(|e| anyhow::anyhow!(e))?
    };

    println!(
        "Parsed {} channels from {}. Subscribing...",
        imports.len(),
        file.display()
    );

    let client = ctx.get_client().await?;
    let mut success_count = 0usize;
    for item in &imports {
        match client.subscribe_to_channel(&item.channel_id).await {
            Ok(()) => {
                success_count += 1;
            }
            Err(e) => {
                eprintln!(
                    "⚠ Failed to subscribe to '{}' ({}): {e}",
                    item.channel_title, item.channel_id
                );
            }
        }
    }

    println!(
        "✓ Successfully imported {success_count}/{} subscriptions!",
        imports.len()
    );
    Ok(())
}
