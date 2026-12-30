return {
  cmd = { "rhai", "lsp", "stdio" },
  filetypes = { "rhai" },
  root_markers = { "Rhai.toml", ".git" },
  -- The plugin opens `rhai-standard:` URIs, see plugin/rhai.lua.
  init_options = { standardDefinitions = true },
  -- The settings of the server, the same as in the VS Code extension.
  settings = { rhai = vim.empty_dict() },
}
