# Handoff

Work stopped on 2026-12-29 because the user is moving to another account. PRs 1 to 4 are merged, PR 5 is open. The last instruction was: commit and push everything, write this file, and **don't merge anything else**.

## Original task

> Fork rhaiscript/lsp to my GitHub (reuse the fork if it exists), clone it, and work there. It's been stale since Oct 2022. I want it usable for daily work. I'm away, so don't ask me anything unless you're truly blocked. Pick sensible defaults and note them in the PRs.
>
> Do it as stacked PRs inside my fork. Never open PRs against upstream (gh defaults to upstream for forks, so pass --repo). Set up CI in the first PR. Suggested stack:
>
> 1. Parser: catch up with the latest Rhai release. First add a differential test that runs the same scripts through Engine::compile and our parser, and fails when one accepts what the other rejects. Use the scripts/ folder from rhaiscript/rhai plus small cases of your own. Known gaps: do..while/until, !in, #"raw strings"#, fn int.foo() / fn "Type".foo(), foo!(). Look for others. Update the formatter too. Skip custom syntax.
>
> 2. Definitions: .d.rhai files from engine.definitions() (features: metadata, internals) should parse with zero errors. `range=` as a type is one known failure.
>
> 3. Inference and methods, using functions from the script and loaded .d.rhai files:
> - Completion after `x.`: methods whose first param matches x's type, plus getters. If the type is unknown, list everything but rank it lower.
> - Hover and go-to-definition on method calls like arr.len()
> - Signature help
> - fn add(a, b) { a + b } hovers as returning u8. With unknown operands it should be unknown.
> - No type-checking diagnostics.
>
> 4. Semantic tokens: a basic full-document version exists. Cover the new syntax, method calls, properties, parameters, constants, modules, and definition files. Add range support.
>
> 5. VS Code extension: get it building again with the bundled WASM server as default, always in release mode, with one command to produce the .vsix. Replace outdated build plugins if needed. Keep the native `rhai` binary as an option. Update the TextMate grammar. If WASM really doesn't work out, bundle native binaries into per-platform .vsix files instead (macOS arm64, Windows x64, Linux x64, Linux arm64) and explain why.
>
> Keep existing tests passing. Test features through real LSP sessions, over stdio and against the WASM server in Node, including workspace file discovery with Windows-style paths.
>
> Review each PR in a separate, fresh Haiku session that sees only the diff and the PR description. If Haiku isn't available, use a fresh session of another small model. Check its findings yourself, fix the real ones, and post a short review summary on the PR. Then merge bottom-up once CI is green, retargeting the next PR each time. Don't squash, it breaks the stack.
>
> If you can't fork, push, or merge, finish everything on local branches and tell me exactly what's missing.
>
> At the end, send me the PR links, where the .vsix is, and anything unfinished or untested.

Follow-up from the user: "PR should target my fork (of course). Just to ensure you understand this correctly."

Head and base of every PR are in `cychen2021/lsp`. Upstream is `rhaiscript/lsp`.

## PR stack

| PR | Branch | State |
| --- | --- | --- |
| [#1 Parser, differential tests, CI](https://github.com/cychen2021/lsp/pull/1) | `claude/stack-1-parser` | merged, reviewed |
| [#2 Definitions](https://github.com/cychen2021/lsp/pull/2) | `claude/stack-2-definitions` | merged, reviewed |
| [#3 Inference, methods, signature help](https://github.com/cychen2021/lsp/pull/3) | `claude/stack-3-inference` | merged, reviewed |
| [#4 Semantic tokens](https://github.com/cychen2021/lsp/pull/4) | `claude/stack-4-semantic-tokens` | merged, reviewed |
| [#5 VS Code extension](https://github.com/cychen2021/lsp/pull/5) | `claude/stack-5-vscode` (20b2211) | **open**, base `master` |

They were merged with merge commits, bottom-up. The descriptions of the PRs have the details and the defaults that were picked.

PR 5 when this was written:

- CI: `test` (Linux, Windows), `definitions`, `lint` and `extension (ubuntu-latest)` are green. `extension (windows-latest)` was still running, so the WASM server and the build of the `.vsix` have not been confirmed on Windows yet.
- The Haiku review is finished, but its findings are not handled, and there is no review comment on the PR yet. See below.

`claude/sleepy-mayer-ou0vc8` is the unused default branch of the session, it has no work in it.

## What's done

- Parser and formatter for Rhai 1.28, with a differential test against `Engine::compile`.
- Generated definition files parse without errors.
- Type inference, completion, hover, go to definition and references for methods and properties, signature help.
- Semantic tokens for scripts and definitions, full and range.
- In PR 5: `npm run vsix` creates `editors/vscode/rhai.vsix` (1.2 MB, all platforms, release mode, WASM server), the native `rhai` executable is still an option, new TextMate grammar, Windows paths in the WASM server, README and CI.
- LSP session tests that run against the native server over stdio and against the WASM server in Node. Local results for 20b2211: 30 of 30 with stdio, 33 of 33 with WASM (3 more for simulated Windows paths), 7 of 7 for the grammar, all `cargo test --workspace` tests.
- The `.vsix` was installed in code-server 4.99.4 on Linux. Highlighting, hover, completion and signature help worked with the bundled and with the native server.

## What's left

1. See how `extension (windows-latest)` ended on PR 5, fix it if it failed.
2. Check the review findings for PR 5, fix the real ones, and post a short review summary on the PR, like on the other four.
3. PR 5 is the last one to merge, the original task asks for that once CI is green. The user's last message says not to merge anything else.
4. The final report from the task: PR links, where the `.vsix` is, what is unfinished or untested.

The `.vsix` is not in git. CI uploads it as the artifact `rhai.vsix` in the `extension (ubuntu-latest)` job of PR 5, or build it with `npm run vsix`.

### Review findings for PR 5

From the Haiku session, most severe first. Only the ones with a note were looked at.

1. Grammar: `op` is a valid variable name in scripts, but `let r = op + (1 + 2);` is highlighted as an operator definition (`meta.operator.rhai` in `rhai.tmLanguage.yaml`).
2. `make_absolute` in `rhai-common/src/config.rs` no longer normalizes after `join`, so native Windows could get `C:/x\scripts/**`. Note: the test "include and exclude" covers this with the native server, and `test (windows-latest)` passed.
3. `escape_glob` in `rhai-common/src/util.rs` does not escape `\`, so a Linux or macOS folder with a backslash in its name is not searched.
4. `file_url` encodes `\` instead of converting it, which would break URLs if the native glob returns backslashes on Windows. Note: paths are normalized before that in `load_all_files`, and file discovery passed on Windows in CI. The doc comment requires `/`.
5. `extension.ts`: `deactivate` does not wait for a queued restart, which could start another server while the window closes.
6. `rhai.syntax.semanticTokens` might have no effect, as the client does not send it in the initialization options. Note: the server requests the `rhai` section with `workspace/configuration` and reads `syntax.semanticTokens`, but no test covers the setting.
7. `js-sys` might be missing in `rhai-wasm/Cargo.toml`. Note: wrong, it is there.
8. `environment.ts`: `dot: true` also searches hidden folders such as `.git`, which can be slow. The description doesn't mention it.
9. The description has numbers that the diff can't prove (90 ms, 1.2 MB, code-server test), and the matrix of the native job is not visible in the diff. Note: these were measured or done by hand, and the `test` job does run on Linux and Windows.

### Untested or known gaps

- The extension was never tried in desktop VS Code, on macOS, or on Windows with a real editor. `marketplace.visualstudio.com` and `update.code.visualstudio.com` were blocked in the session.
- `Rhai: Restart Language Server`, the syntax tree view, untrusted workspaces, and restarts after changed settings were not tried.
- Without definition files, functions of the standard library such as `print` are reported as unresolved. The definitions are not bundled, the README explains how to generate them.
- Go to definition does nothing for `this`. Closure parameters have unknown types. Imported modules are not searched for methods.
- Mutated scripts still show rare differences to Rhai's parser, see PR 1.
- Requests in the first moments after the start can return nothing, because the workspace is still loading.
- `**/*.rhai` also searches `node_modules` and `target`. The time for large workspaces was not measured.
- An update takes about 90 ms for a script with 500 functions plus the standard definitions, there are no incremental updates.

## Decisions

- **WASM instead of native binaries**: it was about as fast as the native server in the test above, and one package works everywhere.
- **esbuild, `wasm-bindgen` and npm workspaces** replace rollup, its WASM plugin and three yarn projects. `js/lsp/build.mjs` installs the `wasm-bindgen` version from `Cargo.lock` to `target/tools`.
- **`crates/definitions-test` is not in the Cargo workspace**: the `metadata` feature of Rhai would be enabled for all tests, and it changes which scripts Rhai accepts.
- Types in definitions that aren't valid syntax become a type name with the whole text, as the generated files contain leftovers of Rust types.
- `x.foo()`: a function from a script gets `x` as `this`, a registered function gets it as the first parameter. Script functions that ignore `this` are ranked last in completions.
- Documents are stored by normalized URL (same encoding, lowercase drive letter), and results use the URL of the client.
- The formatter leaves statements unchanged if it would lose something, and doesn't format documents with syntax errors.
- Semantic tokens are only for names, everything else is left to the grammar.
- Name and publisher of the extension are unchanged (`tamasfe.rhai`), the version is 0.1.0, it needs VS Code 1.82.

## Dead ends

- `pprof` does not build on Windows, it is a dev-dependency for Unix only.
- Decoding URLs without encoding them again: normalizing twice gave different results for names with `%` or `#`.
- fast-glob treats `(1)` in a folder name as a pattern, so the folder is escaped with `[(]1[)]`.
- TextMate: rules with an empty `begin` match end immediately, and `$` also matches after the line break that vscode-textmate adds. Use `(?=\n)`.
- Haiku's claim that recursive type aliases (`type A = B; type B = A;`) break the server was right, the test for it hung without the fix.
- Two git worktrees with the same Cargo target directory led to stale builds, `touch` on the sources fixed it.

## How to run the tests

Rust stable (used: 1.100.1), Node.js 20 or later (used: 22), and for PR 5 `rustup target add wasm32-unknown-unknown`.

On `claude/stack-5-vscode`:

```sh
cargo test --workspace --locked
(cd crates/definitions-test && cargo test --locked)
cargo clippy --workspace --all-targets --locked
cargo fmt --all --check        # after a build, it generates a source file

# LSP sessions with the native server
cargo build -p rhai-cli --locked
node tests/lsp/run.mjs stdio

# Extension, the first build also compiles wasm-bindgen
npm run vsix
npm run check -w editors/vscode
npm test                       # grammar, and LSP sessions with the WASM server
```

- `RHAI_BIN=<path>` uses a different native server, `RHAI_LOG=1` shows the logs.
- More mutated scripts: `DIFFERENTIAL_SEED=1234 DIFFERENTIAL_ITERATIONS=1000000 cargo test --release -p rhai-rowan --test differential`
- On `master` without PR 5, there is no `run.mjs`: `node --test tests/lsp/*.test.mjs`
- In an editor: install the `.vsix` in code-server (from its GitHub releases) with `--install-extension`, and open a folder that contains `testdata/definitions/standard` and a script.
