# Rhai for Neovim

File type, syntax highlighting and the Rhai language server, including go to
definition into the standard library. Neovim 0.11 or later is required.

## Installation

Install the language server from the root of the repository, it has to be in the `PATH`:

```sh
cargo install --locked --path crates/rhai-cli
```

Then add this directory to the `runtimepath`, for example with [lazy.nvim](https://github.com/folke/lazy.nvim):

```lua
{ dir = "/path/to/lsp/editors/nvim", name = "rhai.nvim", lazy = false }
```

## Rainbow identifiers

Every variable, parameter and property name can get its own color. This works
for every language whose server sends semantic tokens, not only Rhai. It is off
by default.

```lua
vim.g.rainbow_identifiers = true
vim.keymap.set("n", "<Leader>r", "<Cmd>RainbowIdentifiers<CR>")
```

`:RainbowIdentifiers` turns it on and off.

## Settings

The settings of the server are the ones of the VS Code extension:

```lua
vim.lsp.config("rhai", {
  settings = { rhai = { standardLibrary = false } },
})
```

Use `cmd` in the same way if the executable is somewhere else.
