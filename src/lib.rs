use anyhow::{anyhow, Result};
use dprint_core::configuration::{
    get_unknown_property_diagnostics, get_value, ConfigKeyMap, ConfigKeyValue,
    ConfigurationDiagnostic, GlobalConfiguration,
};
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use dprint_core::generate_plugin_code;
use dprint_core::plugins::{
    CheckConfigUpdatesMessage, ConfigChange, FileMatchingInfo, FormatResult, PluginInfo,
    PluginResolveConfigurationResult, SyncFormatRequest, SyncHostFormatRequest, SyncPluginHandler,
};

pub mod algebra;
pub mod catalog;
pub mod catalog_extra;
pub mod catalog_v20;
pub mod catalog_v21;
pub mod catalog_v22;
pub mod catalog_v23;
pub mod catalog_v24;
pub mod ast;
pub mod convert;
pub mod format;
pub mod formatter;
pub mod quoted;
pub mod recover;

/// The plugin's resolved configuration: the `.formatter.exs` options `mix format` reads.
pub type Configuration = format::Options;

#[derive(Default)]
pub struct ElixirPluginHandler;

/// Reads `localsWithoutParens`: a list of `"name/arity"` or `"name/*"` entries. A bad entry is reported.
fn read_locals(
    config: &mut ConfigKeyMap,
    diagnostics: &mut Vec<ConfigurationDiagnostic>,
) -> Vec<(String, formatter::Arity)> {
    let Some(value) = config.shift_remove("localsWithoutParens") else {
        return Vec::new();
    };
    let ConfigKeyValue::Array(entries) = value else {
        diagnostics.push(ConfigurationDiagnostic {
            property_name: "localsWithoutParens".to_string(),
            message: "Expected a list of \"name/arity\" or \"name/*\" strings".to_string(),
        });
        return Vec::new();
    };
    let mut locals = Vec::new();
    for (index, entry) in entries.into_iter().enumerate() {
        match entry {
            ConfigKeyValue::String(text) if format::parse_local(&text).is_some() => {
                locals.extend(format::parse_local(&text));
            }
            _ => diagnostics.push(ConfigurationDiagnostic {
                property_name: format!("localsWithoutParens[{index}]"),
                message: "Expected a string of the form \"name/arity\" or \"name/*\"".to_string(),
            }),
        }
    }
    locals
}

impl SyncPluginHandler<Configuration> for ElixirPluginHandler {
    fn plugin_info(&mut self) -> PluginInfo {
        PluginInfo {
            name: env!("CARGO_PKG_NAME").to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            config_key: "elixir".to_string(),
            help_url: "https://github.com/mridang/dprint-elixir".to_string(),
            config_schema_url: String::new(),
            update_url: None,
        }
    }

    fn license_text(&mut self) -> String {
        "Apache-2.0".to_string()
    }

    fn resolve_config(
        &mut self,
        mut config: ConfigKeyMap,
        global: &GlobalConfiguration,
    ) -> PluginResolveConfigurationResult<Configuration> {
        let defaults = Configuration::default();
        let mut diagnostics = Vec::new();
        let line_width = get_value(
            &mut config,
            "lineWidth",
            global.line_width.unwrap_or(defaults.line_width as u32),
            &mut diagnostics,
        );
        let locals_without_parens = read_locals(&mut config, &mut diagnostics);
        let force_do_end_blocks = get_value(
            &mut config,
            "forceDoEndBlocks",
            defaults.force_do_end_blocks,
            &mut diagnostics,
        );
        let normalize_bitstring_modifiers = get_value(
            &mut config,
            "normalizeBitstringModifiers",
            defaults.normalize_bitstring_modifiers,
            &mut diagnostics,
        );
        let migrate_call_parens_on_pipe = get_value(
            &mut config,
            "migrateCallParensOnPipe",
            defaults.migrate_call_parens_on_pipe,
            &mut diagnostics,
        );
        let migrate_charlists_as_sigils = get_value(
            &mut config,
            "migrateCharlistsAsSigils",
            defaults.migrate_charlists_as_sigils,
            &mut diagnostics,
        );
        let migrate_unless = get_value(
            &mut config,
            "migrateUnless",
            defaults.migrate_unless,
            &mut diagnostics,
        );
        diagnostics.extend(get_unknown_property_diagnostics(config));
        PluginResolveConfigurationResult {
            config: Configuration {
                line_width: line_width as usize,
                locals_without_parens,
                force_do_end_blocks,
                normalize_bitstring_modifiers,
                migrate_call_parens_on_pipe,
                migrate_charlists_as_sigils,
                migrate_unless,
            },
            diagnostics,
            file_matching: FileMatchingInfo {
                file_extensions: vec!["ex".into(), "exs".into()],
                file_names: vec![],
            },
        }
    }

    fn check_config_updates(
        &self,
        _message: CheckConfigUpdatesMessage,
    ) -> Result<Vec<ConfigChange>> {
        Ok(vec![])
    }

    fn format(
        &mut self,
        request: SyncFormatRequest<Configuration>,
        _host: impl FnMut(SyncHostFormatRequest) -> FormatResult,
    ) -> FormatResult {
        if request.range.is_some() {
            return Ok(None);
        }
        // Invalid UTF-8 is an error, never silently rewritten with replacement characters.
        let src = std::str::from_utf8(&request.file_bytes)
            .map_err(|e| anyhow!("elixir: invalid UTF-8: {e}"))?;
        let out = format::format_with(src, request.config).map_err(|e| anyhow!("elixir: {e}"))?;
        if out == src {
            return Ok(None);
        }
        Ok(Some(out.into_bytes()))
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
generate_plugin_code!(ElixirPluginHandler, ElixirPluginHandler);
