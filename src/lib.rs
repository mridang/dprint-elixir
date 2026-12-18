#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use dprint_core::generate_plugin_code;
use anyhow::{anyhow, Result};
use dprint_core::configuration::{get_unknown_property_diagnostics, get_value, ConfigKeyMap, GlobalConfiguration};
use dprint_core::plugins::{
    CheckConfigUpdatesMessage, ConfigChange, FileMatchingInfo, FormatResult, PluginInfo,
    PluginResolveConfigurationResult, SyncFormatRequest, SyncHostFormatRequest, SyncPluginHandler,
};
use serde::Serialize;

pub mod algebra;
pub mod ast;
pub mod convert;
pub mod format;
pub mod formatter;
pub mod quoted;
pub mod recover;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Configuration {
    pub line_width: u32,
}

#[derive(Default)]
pub struct ElixirPluginHandler;

impl SyncPluginHandler<Configuration> for ElixirPluginHandler {
    fn plugin_info(&mut self) -> PluginInfo {
        PluginInfo {
            name: env!("CARGO_PKG_NAME").to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            config_key: "elixir".to_string(),
            help_url: "https://github.com/mridang/dprint-plugin-rusty".to_string(),
            config_schema_url: String::new(),
            update_url: None,
        }
    }
    fn license_text(&mut self) -> String { "Apache-2.0".to_string() }
    fn resolve_config(&mut self, config: ConfigKeyMap, global: &GlobalConfiguration) -> PluginResolveConfigurationResult<Configuration> {
        let mut config = config;
        let mut diagnostics = Vec::new();
        let line_width = get_value(&mut config, "lineWidth", global.line_width.unwrap_or(98), &mut diagnostics);
        diagnostics.extend(get_unknown_property_diagnostics(config));
        PluginResolveConfigurationResult {
            config: Configuration { line_width },
            diagnostics,
            file_matching: FileMatchingInfo {
                file_extensions: vec!["ex".into(), "exs".into()],
                file_names: vec![],
            },
        }
    }
    fn check_config_updates(&self, _m: CheckConfigUpdatesMessage) -> Result<Vec<ConfigChange>> { Ok(vec![]) }
    fn format(&mut self, request: SyncFormatRequest<Configuration>, _h: impl FnMut(SyncHostFormatRequest) -> FormatResult) -> FormatResult {
        if request.range.is_some() { return Ok(None); }
        let src = String::from_utf8_lossy(&request.file_bytes);
        let out = format::format(&src, request.config.line_width as usize).map_err(|e| anyhow!("elixir: {e}"))?;
        Ok(Some(out.into_bytes()))
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
dprint_core::generate_plugin_code!(ElixirPluginHandler, ElixirPluginHandler);
