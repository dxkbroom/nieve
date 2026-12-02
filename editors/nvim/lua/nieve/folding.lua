local M = {}
local api = vim.api

-- Window-local fold options must be restored when a window stops showing a
-- Nieve buffer, otherwise they leak into unrelated buffers.
local previous = {}

local function enable(win)
    if previous[win] then
        return
    end
    local options = vim.wo[win][0]
    previous[win] = {
        foldmethod = options.foldmethod,
        foldexpr = options.foldexpr,
        foldtext = options.foldtext,
        foldlevel = options.foldlevel,
    }
    options.foldlevel = 99
    options.foldmethod = "expr"
    options.foldexpr = "v:lua.vim.lsp.foldexpr()"
    options.foldtext = "v:lua.vim.lsp.foldtext()"
end

local function disable(win)
    local saved = previous[win]
    if not saved then
        return
    end
    previous[win] = nil
    if api.nvim_win_is_valid(win) then
        local options = vim.wo[win][0]
        options.foldmethod = saved.foldmethod
        options.foldexpr = saved.foldexpr
        options.foldtext = saved.foldtext
        options.foldlevel = saved.foldlevel
    end
end

function M.setup()
    local group = api.nvim_create_augroup("NieveFolding", { clear = true })
    api.nvim_create_autocmd({ "BufWinEnter", "WinEnter" }, {
        group = group,
        callback = function()
            local win = api.nvim_get_current_win()
            if vim.b[api.nvim_get_current_buf()].nieve_folding then
                enable(win)
            else
                disable(win)
            end
        end,
    })
    api.nvim_create_autocmd("BufWinLeave", {
        group = group,
        callback = function(event)
            local win = api.nvim_get_current_win()
            -- Closing a background quickfix window leaves the source window current.
            if api.nvim_win_get_buf(win) == event.buf then
                disable(win)
            end
        end,
    })
    api.nvim_create_autocmd("WinClosed", {
        group = group,
        callback = function(args)
            previous[tonumber(args.match)] = nil
        end,
    })
end

function M.attach(event, enabled)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve"
        or not client:supports_method("textDocument/foldingRange") then
        return
    end

    local buf = event.buf
    vim.b[buf].nieve_folding = enabled
    for _, win in ipairs(vim.fn.win_findbuf(buf)) do
        if enabled then
            enable(win)
        else
            disable(win)
        end
    end
end

return M
