# Rhai

Language support for [Rhai](https://rhai.rs) scripts and definition files (`.d.rhai`): completion, hover, signature help, go to definition, references, renaming, formatting, document symbols, and highlighting.

## Functions of your application

All `.rhai` files in the workspace are loaded, use a `Rhai.toml` in the root of the workspace to change this:

```toml
[source]
include = ["scripts/**/*.rhai", "definitions/*.d.rhai"]
exclude = ["scripts/old/**"]
```

The extension does not know the functions that your application registers, or the standard library. Generate definition files for them with [`engine.definitions()`](https://docs.rs/rhai/latest/rhai/struct.Engine.html#method.definitions).

## Language server

The extension contains a language server that works on every platform. Set `rhai.executable.bundled` to `false` to use a native `rhai` executable from the `PATH`, or the one in `rhai.executable.path`.
