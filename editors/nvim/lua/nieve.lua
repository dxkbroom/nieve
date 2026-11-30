local M = {}

local function setup_hover(event)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve" then
        return
    end

    local mapping = vim.api.nvim_buf_call(event.buf, function()
        return vim.fn.maparg("K", "n", false, true)
    end)
    if mapping.lhs and mapping.desc ~= "vim.lsp.buf.hover()" then
        return
    end

    vim.keymap.set("n", "K", function()
        local border = vim.o.winborder == "" and "rounded" or nil
        vim.lsp.buf.hover({ border = border })
    end, { buffer = event.buf, desc = "Nieve hover" })
end

---@class NieveOptions
---@field lsp? boolean Enable the Nieve language server (default true).
---@field cmd? string[] Command used to start the server (default `nieve lsp start`).
---@field parser_path? string Path to a compiled Nieve parser outside runtimepath.

---@param opts? NieveOptions
function M.setup(opts)
    opts = opts or {}

    vim.filetype.add({ extension = { nv = "nieve" } })

    local group = vim.api.nvim_create_augroup("Nieve", { clear = true })
    vim.api.nvim_create_autocmd("LspAttach", {
        group = group,
        callback = setup_hover,
    })
    vim.api.nvim_create_autocmd("FileType", {
        group = group,
        pattern = "nieve",
        callback = function(event)
            local path = opts.parser_path
            if path and vim.fn.filereadable(path) == 0 then
                path = nil
            end
            if vim.treesitter.language.add("nieve", { path = path }) then
                vim.treesitter.start(event.buf, "nieve")
            end
        end,
    })

    vim.lsp.config("nieve", {
        cmd = opts.cmd or { "nieve", "lsp", "start" },
        filetypes = { "nieve" },
        root_markers = { "workspace.nv", "package.nv", ".git" },
    })

    vim.lsp.enable("nieve", opts.lsp ~= false)
end

return M
