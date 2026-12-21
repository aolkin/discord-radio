use crate::state::Data;
use anyhow::Context as _;
use serenity::all::CreateInteractionResponse;

/// Open the live audio visualizer
#[poise::command(slash_command, guild_only)]
#[tracing::instrument(skip_all, fields(guild_id = ctx.interaction.guild_id.map(|id| id.get())))]
pub async fn visualizer(
    ctx: poise::ApplicationContext<'_, Data, anyhow::Error>,
) -> anyhow::Result<()> {
    ctx.interaction
        .create_response(ctx.http(), CreateInteractionResponse::LaunchActivity)
        .await
        .context("launching the visualizer Activity")
}
