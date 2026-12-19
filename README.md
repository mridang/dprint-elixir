# dprint-plugin-elixir

A [dprint](https://dprint.dev) plugin that formats Elixir source files the way `mix format` does. The goal is byte-for-byte identical output to the Elixir formatter in Elixir 1.20.5, the release this plugin tracks. A project can switch to dprint without its files changing.

The plugin handles files with the `.ex` and `.exs` extensions. Files with the `.heex` extension are not handled, since the HTML-embedded templates need a separate formatter.

## Installing

Each release publishes the WebAssembly plugin as a release asset named `elixir.wasm`. Add its download URL to the `plugins` list of `dprint.json`, replacing `<version>` with the release tag. Tags carry a `v` prefix, so the release 1.0.0 is tagged `v1.0.0`. The options described in the next section go under the `elixir` key of the same file.

```json
{
  "plugins": [
    "https://github.com/mridang/dprint-elixir/releases/download/v<version>/elixir.wasm"
  ]
}
```

dprint asks for a checksum of a remote plugin, which it prints the first time it is run with the file. The release page lists every version at https://github.com/mridang/dprint-elixir/releases.

To build the plugin from source, run `make build` with the Rust toolchain pinned in `rust-toolchain.toml`. The build writes the plugin to `build/elixir.wasm`, and you can point the `plugins` list at that file with a relative path.

## Configuration

The options live under the `elixir` key of `dprint.json`. Every option is optional, and the defaults match `mix format` run without a `.formatter.exs`.

- `lineWidth` is the column the formatter fills lines to. It defaults to the global `lineWidth` of dprint, which is 98 unless you set otherwise.
- `localsWithoutParens` is a list of calls that the formatter writes without parentheses, in addition to the built-in list that Elixir uses. Each entry is written `"name/arity"`, or `"name/*"` for any arity, the same as the keyword list in `.formatter.exs`. An entry that does not follow that form is reported as a configuration problem.
- `forceDoEndBlocks` makes the formatter write every `do` block with `do` and `end`, never in keyword style. It defaults to `false`.
- `normalizeBitstringModifiers` makes the formatter normalise the modifiers of `<<>>` segments. This is the `migrate_bitstring_modifiers` option of Elixir's formatter, and it defaults to `false`.

An example that matches a project with a `.formatter.exs` listing two local calls:

```json
{
  "lineWidth": 98,
  "elixir": {
    "localsWithoutParens": ["assert_receive/2", "step/*"],
    "forceDoEndBlocks": false,
    "normalizeBitstringModifiers": false
  }
}
```

## Behaviour on errors

A file that Elixir cannot parse is an error, and the plugin reports it and leaves the file unchanged. Invalid UTF-8 is also an error, so the plugin never writes replacement characters into a file. The plugin formats a whole file only: a range format request is ignored.

## Development

The tests need the Rust toolchain pinned in `rust-toolchain.toml`. Run `make test` for the unit and fixture tests, `make lint` to format the code and run clippy, and `make build` to produce `build/elixir.wasm`. The corpus test compares the plugin with the output of `mix format` for a directory of files. To run it, set the `ORACLE_DIR` environment variable to that directory. Set `ORACLE_WIDTH` and `ORACLE_EXPECTED` to choose the line width and the expected-output directory.
