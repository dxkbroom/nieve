local M = {}
local api = vim.api

function M.setup()
    -- Nieve marks declarations as writes and uses as reads. Neovim does not
    -- define these groups itself, so give them visible defaults.
    api.nvim_set_hl(0, "LspReferenceText", { link = "Visual", default = true })
    api.nvim_set_hl(0, "LspReferenceRead", { link = "Visual", default = true })
    api.nvim_set_hl(0, "LspReferenceWrite", { link = "Visual", bold = true, default = true })
end

function M.attach(event, enabled)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve"
        or not client:supports_method("textDocument/documentHighlight") then
        return
    end

    local buf = event.buf
    local group = "NieveDocumentHighlight" .. buf
    if not enabled then
        pcall(api.nvim_del_augroup_by_name, group)
        return
    end

    local id = api.nvim_create_augroup(group, { clear = true })
    api.nvim_create_autocmd({ "CursorHold", "CursorHoldI" }, {
        group = id,
        buffer = buf,
        callback = vim.lsp.buf.document_highlight,
    })
    api.nvim_create_autocmd("CursorMoved", {
        group = id,
        buffer = buf,
        callback = vim.lsp.buf.clear_references,
    })
end

return M
