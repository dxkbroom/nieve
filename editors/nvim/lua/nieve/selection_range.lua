local M = {}

local defaults = {
    expand = "<C-Space>",
    shrink = "<C-Backspace>",
}

function M.attach(event, enabled, keys)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve"
        or not client:supports_method("textDocument/selectionRange") then
        return
    end

    local buf = event.buf
    keys = vim.tbl_extend("force", defaults, keys or {})
    if not enabled then
        pcall(vim.keymap.del, { "n", "x" }, keys.expand, { buffer = buf })
        pcall(vim.keymap.del, { "n", "x" }, keys.shrink, { buffer = buf })
        return
    end

    vim.keymap.set({ "n", "x" }, keys.expand, function()
        vim.lsp.buf.selection_range(1)
    end, { buffer = buf, desc = "Expand Nieve selection range" })
    vim.keymap.set({ "n", "x" }, keys.shrink, function()
        vim.lsp.buf.selection_range(-1)
    end, { buffer = buf, desc = "Shrink Nieve selection range" })
end

return M
