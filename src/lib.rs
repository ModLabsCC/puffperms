//! Permissions for Puffkin servers, with the commands, the features and the web editor of LuckPerms.
//!
//! This file tells Puffkin what the plugin is. The rest is in the modules:
//!
//! - `server` listens to commands and events of the server
//! - `app` holds groups, tracks and players, saves changes and shares them with other servers
//! - `core` works out who has which permission
//! - `commands` has everything after `/lp`
//! - `storage`, `messaging` and `puffcube` talk to files, databases and other servers
//! - `web`, `verbose` and `tree` belong to the website of LuckPerms

use puffkin_plugin_api::ipc::{IpcMessage, PluginId};
use puffkin_plugin_api::{Context, Plugin, PluginMetadata, register_plugin};

mod api;
mod app;
mod backup;
mod chat;
mod commands;
mod core;
mod languages;
mod messages;
mod messaging;
mod net;
mod placeholders;
mod puffcube;
mod server;
mod storage;
#[cfg(test)]
mod testing;
mod tree;
mod verbose;
mod web;

struct PuffPerms;

impl Plugin for PuffPerms {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: env!("CARGO_PKG_NAME").into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["ModLabs".into()],
            description: env!("CARGO_PKG_DESCRIPTION").into(),
            dependencies: Vec::new(),
            permissions: vec![
                // Groups, players and settings are files in plugins/data/puffperms
                "fs.write.data".into(),
                // Puffcube, and the website of LuckPerms for the editor
                "http.outbound".into(),
                // Databases, Redis and NATS
                "network.tcp.connect".into(),
                // Finds a database by its name
                "network.dns".into(),
            ],
        }
    }

    async fn on_load(&self, context: Context) -> Result<(), String> {
        server::load(context).await
    }

    async fn on_unload(&self, _: Context) -> Result<(), String> {
        server::unload().await;
        Ok(())
    }

    async fn handle_ipc_message(
        &self,
        _: PluginId,
        message: IpcMessage,
    ) -> Result<IpcMessage, String> {
        server::answer(message).await
    }
}

register_plugin!(PuffPerms);
