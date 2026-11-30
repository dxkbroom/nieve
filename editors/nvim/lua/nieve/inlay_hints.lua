local M = {}

function M.attach(event, enabled)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve" or not client:supports_method("textDocument/inlayHint") then
        return
    end

    local buf = event.buf
    local filter = { bufnr = buf }
    vim.api.nvim_buf_create_user_command(buf, "NieveInlayHints", function()
        vim.lsp.inlay_hint.enable(not vim.lsp.inlay_hint.is_enabled(filter), filter)
    end, { desc = "Toggle Nieve parameter type hints in this buffer" })

    -- Apply the Nieve setting after generic LspAttach handlers have run.
    vim.schedule(function()
        if vim.api.nvim_buf_is_valid(buf) and vim.lsp.buf_is_attached(buf, client.id) then
            vim.lsp.inlay_hint.enable(enabled, filter)
        end
    end)
end

return M
