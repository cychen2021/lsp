-- Like "Rainbow Identifier" in VS Code: every variable, parameter and property
-- name gets its own color, the same name always the same one. It works for every
-- language whose server sends semantic tokens. It is off unless
-- `vim.g.rainbow_identifiers` is true, toggle it with :RainbowIdentifiers.
if vim.g.vscode then
  return
end

-- Bright, and none close to the cyan that many color schemes use for strings.
local colors = {
  "#ff5f5f", "#ff9e1f", "#ffe135", "#a6ff3d", "#4dafff",
  "#c792ff", "#ff5fe0", "#ff8fb0",
}
local kinds = { variable = true, parameter = true, property = true }

local function set_colors()
  for i, color in ipairs(colors) do
    vim.api.nvim_set_hl(0, "RainbowIdentifier" .. i, { fg = color, bold = true })
  end
end
set_colors()

local group = vim.api.nvim_create_augroup("rainbow_identifiers", {})
vim.api.nvim_create_autocmd("ColorScheme", { group = group, callback = set_colors })
vim.api.nvim_create_autocmd("LspTokenUpdate", {
  group = group,
  callback = function(ev)
    local token = ev.data.token
    if not vim.g.rainbow_identifiers or not kinds[token.type] then
      return
    end
    local name = vim.api.nvim_buf_get_text(ev.buf, token.line, token.start_col, token.line, token.end_col, {})[1]
    local index = tonumber(vim.fn.sha256(name):sub(1, 6), 16) % #colors + 1
    vim.lsp.semantic_tokens.highlight_token(token, ev.buf, ev.data.client_id, "RainbowIdentifier" .. index)
  end,
})

vim.api.nvim_create_user_command("RainbowIdentifiers", function()
  vim.g.rainbow_identifiers = not vim.g.rainbow_identifiers
  vim.lsp.semantic_tokens.force_refresh()
  vim.notify("Rainbow identifiers " .. (vim.g.rainbow_identifiers and "on" or "off"))
end, {})
