
# Rhai LSP

Language server and VS Code extension for [Rhai](https://rhai.rs) scripts and definition files (`.d.rhai`).

It supports the syntax of Rhai 1.28, except for custom syntax. The main features are completion, hover, signature help, inlay hints, go to definition, references, renaming, formatting, document symbols, and semantic highlighting.

## VS Code extension

One command builds the language server to WebAssembly in release mode, and packages it with the extension:

```sh
npm run vsix
```

The result is `editors/vscode/rhai.vsix`, it works on every platform:

```sh
code --install-extension editors/vscode/rhai.vsix --force
```

You need stable [Rust](https://rustup.rs/) with the WebAssembly target (`rustup target add wasm32-unknown-unknown`) and [Node.js](https://nodejs.org) 20 or later. The matching version of `wasm-bindgen` is installed to `target/tools` by the first build, this takes some minutes.

### Functions of your application

The server knows the standard library of Rhai, and all functions that are in scripts or definition files. It loads all `.rhai` files in the workspace. Generate definitions for everything else that is registered in your engine with the `metadata` and `internals` features of Rhai:

```rust
engine
    .definitions()
    .with_headers(true)
    .write_to_dir("definitions")?;
```

These also contain the standard library with exactly the packages and features of your engine, then the included one is not used. Set `"rhai.standardLibrary": false` if your engine has no standard library.

Use a `Rhai.toml` in the root of the workspace to choose the files:

```toml
[source]
include = ["scripts/**/*.rhai", "definitions/*.d.rhai"]
exclude = ["scripts/old/**"]
```

### Native executable

The extension can also use a native `rhai` executable, for example to debug the server:

```sh
cargo install --path crates/rhai-cli
```

Then set `"rhai.executable.bundled": false`. The executable is searched in the `PATH`, or set `"rhai.executable.path"`. Other editors can start the server with `rhai lsp stdio`.

The included definitions of the standard library are not files on the disk. Clients that support go to definition for them have to set `standardDefinitions: true` in the initialization options, and request the content of `rhai-standard:` URIs with `rhai/standardDefinitions`, the parameters are `{ uri }` and the result is `{ text }`.

## Neovim plugin

See [`editors/nvim`](editors/nvim).

## Requirements

- Stable Rust toolchain (e.g. via [rustup](https://rustup.rs/))
- Node.js 20 or later for the extension and the tests of the server

## Project Structure

### [`crates/rowan`](crates/rhai-rowan)

Rhai syntax and a recursive descent parser based on [Rowan](https://github.com/rust-analyzer/rowan).

The high-level syntax ([ungrammar](https://rust-analyzer.github.io/blog/2020/10/24/introducing-ungrammar.html)) definition is found in [crates/rowan/src/ast/rhai.ungram](crates/rhai-rowan/src/ast/rhai.ungram). The parser mimics the structure and produces a fitting CST.

### [`crates/lsp`](crates/rhai-lsp)

The LSP server implementation backed up by [lsp-async-stub](https://github.com/tamasfe/taplo/tree/master/crates/lsp-async-stub).

It is used by the `rhai` executable ([`crates/rhai-cli`](crates/rhai-cli)), and compiled to WebAssembly for the extension ([`crates/rhai-wasm`](crates/rhai-wasm)).

### [`crates/sourcegen`](crates/rhai-sourcegen)

Crate for source generation.

Currently only some node types and helper macros are generated from the ungrammar definition. Later the AST will also be generated from it.

### [`js`](js)

JavaScript packages for the WebAssembly server.

### [`editors/vscode`](editors/vscode)

The VS Code extension, it bundles the WebAssembly server.

## Tests

Run all tests with `cargo test`.

[Parser tests](crates/rhai-rowan/tests) are based on scripts found in [`testdata`](testdata).

The [differential tests](crates/rhai-rowan/tests/differential.rs) run the same scripts through `Engine::compile` and our parser, and fail if one accepts something that the other rejects. Set `DIFFERENTIAL_SEED` and `DIFFERENTIAL_ITERATIONS` to look for new differences with mutated scripts:

```sh
DIFFERENTIAL_SEED=1234 DIFFERENTIAL_ITERATIONS=1000000 cargo test --release -p rhai-rowan --test differential
```

The [LSP tests](tests/lsp) are sessions with the actual servers, both have to pass the same tests:

```sh
cargo build -p rhai-cli && node tests/lsp/run.mjs stdio
npm ci && npm run build && node tests/lsp/run.mjs wasm
```

`node --test tests/grammar.test.mjs` tests the TextMate grammar.

## Benchmarks

Run benchmarks with `cargo bench`.

Current parser results:

![bench](images/bench.png)

We can only go up from here. (although it is 3 times faster than a similar LALR generated parser)

## Profiling

To profile the parser, run `cargo bench --bench parse -- --profile-time 5`.

The flame graph outputs can be found in `target/criterion/profile` afterwards.

## Contributing

The documentation is still pretty much WIP (as everything else). All contributions are welcome!

### Development Process

- `npm run build` builds everything for the extension, `npm run package` also creates the `.vsix`.
- `RHAI_LOG=1` shows the logs of the server in the LSP tests.
- The easiest way to work on the server is the native executable, see [above](#native-executable). Logs are visible in the `Rhai` output of VS Code, set `RUST_LOG=debug` in `rhai.executable.environment` for more. Use `Rhai: Restart Language Server` after you built it again.
