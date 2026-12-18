# dprint-plugin-elixir

A [dprint](https://dprint.dev) plugin that formats Elixir source files the way `mix format` does. The goal is byte-for-byte identical output to the Elixir formatter in the Elixir release it tracks, so a project can switch to dprint without its files changing.

The plugin handles files with the `.ex` and `.exs` extensions. Files with the `.heex` extension are not handled, since the HTML-embedded templates need a separate formatter.

## Installing

Add the plugin to the `plugins` list of your `dprint.json`, and pin its checksum as dprint asks. The WebAssembly build of the plugin is published with each release, and its URL is the one to put in the list.

```json
{
  "plugins": [
    "https://plugins.dprint.dev/mridang/elixir-x.y.z.wasm"
  ]
}
```

Replace the URL with the release you want. dprint downloads and caches the plugin on first use.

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

A file that Elixir would not parse is an error, and the plugin reports it and leaves the file unchanged. Invalid UTF-8 is also an error, so the plugin never writes replacement characters into a file. The plugin formats a whole file only: a range format request is ignored.

## Development

The tests need the Rust toolchain in `devbox.json`. Run `devbox run -- cargo test` for the unit and fixture tests. The corpus test compares against the output of `mix format` for a directory of files, and runs only when the `ORACLE_DIR` environment variable points at that directory. Set `ORACLE_WIDTH` and `ORACLE_EXPECTED` to choose the line width and the expected-output directory.
