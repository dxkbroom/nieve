local M = {}

---@class NieveOptions
---@field lsp? boolean Enable the Nieve language server (default true).
---@field cmd? string[] Command used to start the server (default `nieve lsp start`).
---@field parser_path? string Path to a compiled Nieve parser outside runtimepath.
---@field inlay_hints? boolean Show expected argument types in Nieve buffers (default false).
---@field document_highlight? boolean Highlight the symbol under the cursor (default true).
---@field folding? boolean Use LSP folding in Nieve windows (default true).
---@field selection_range? boolean Add incremental selection keymaps (default true).
---@field selection_range_keys? { expand?: string, shrink?: string } Keymaps for incremental selection.
---@field code_actions? boolean Show Nieve quick fixes in a cursor-side menu (default true).
---@field docs_cmd? string[] Executable and prefix used to run `nieve docs`.

---@param topic? string Embedded topic ID or alias. Omit it to pick a topic.
function M.docs(topic)
    require("nieve.docs").open(topic)
end

---@param opts? NieveOptions
function M.setup(opts)
    opts = opts or {}
    require("nieve.docs").setup(opts.docs_cmd, opts.cmd)
    if opts.document_highlight ~= false then
        require("nieve.document_highlight").setup()
    end
    require("nieve.folding").setup()

    vim.filetype.add({ extension = { nv = "nieve" } })
    local function load_parser()
        local path = opts.parser_path
        if path and vim.fn.filereadable(path) == 0 then
            path = nil
        end
        return vim.treesitter.language.add("nieve", { path = path })
    end
    load_parser()

    local group = vim.api.nvim_create_augroup("Nieve", { clear = true })
    local code_actions = require("nieve.code_actions")
    code_actions.setup(opts.code_actions ~= false)
    vim.api.nvim_create_autocmd("LspAttach", {
        group = group,
        callback = function(event)
            require("nieve.hover").attach(event)
            code_actions.attach(event)
            require("nieve.inlay_hints").attach(event, opts.inlay_hints == true)
            require("nieve.document_highlight").attach(event, opts.document_highlight ~= false)
            require("nieve.folding").attach(event, opts.folding ~= false)
            require("nieve.selection_range").attach(
                event,
                opts.selection_range ~= false,
                opts.selection_range_keys
            )
        end,
    })
    vim.api.nvim_create_autocmd("FileType", {
        group = group,
        pattern = "nieve",
        callback = function(event)
            vim.bo[event.buf].commentstring = "// %s"
            if load_parser() then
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
