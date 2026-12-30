if vim.g.loaded_rhai or vim.g.vscode then
  return
end
vim.g.loaded_rhai = true

vim.lsp.enable("rhai")

-- The definitions of the standard library are not files, they are part of the
-- server. Go to definition opens them with this.
vim.api.nvim_create_autocmd("BufReadCmd", {
  group = vim.api.nvim_create_augroup("rhai_standard_definitions", {}),
  pattern = "rhai-standard://*",
  callback = function(ev)
    local client = vim.lsp.get_clients({ name = "rhai" })[1]
    if not client then
      vim.notify("rhai: the language server is not running", vim.log.levels.ERROR)
      return
    end

    local response, err = client:request_sync("rhai/standardDefinitions", { uri = ev.match }, 5000, ev.buf)
    local text = response and response.result and response.result.text
    if not text then
      local reason = err or (response and response.err and response.err.message) or "no content"
      vim.notify("rhai: " .. ev.match .. ": " .. reason, vim.log.levels.ERROR)
      return
    end

    vim.bo[ev.buf].modifiable = true
    vim.api.nvim_buf_set_lines(ev.buf, 0, -1, false, vim.split(text, "\n"))
    vim.bo[ev.buf].buftype = "nofile"
    vim.bo[ev.buf].swapfile = false
    vim.bo[ev.buf].modifiable = false
    vim.bo[ev.buf].modified = false
    vim.bo[ev.buf].filetype = "rhai"
  end,
})
