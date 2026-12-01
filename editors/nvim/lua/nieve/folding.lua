local M = {}
local api = vim.api

-- Window-local fold options must be restored when a window stops showing a
-- Nieve buffer, otherwise they leak into unrelated buffers.
local previous = {}

local function enable(win)
    if previous[win] then
        return
    end
    previous[win] = {
        foldmethod = vim.wo[win].foldmethod,
        foldexpr = vim.wo[win].foldexpr,
        foldtext = vim.wo[win].foldtext,
    }
    vim.wo[win].foldmethod = "expr"
    vim.wo[win].foldexpr = "v:lua.vim.lsp.foldexpr()"
    vim.wo[win].foldtext = "v:lua.vim.lsp.foldtext()"
end

local function disable(win)
    local saved = previous[win]
    if not saved then
        return
    end
    previous[win] = nil
    if api.nvim_win_is_valid(win) then
        vim.wo[win].foldmethod = saved.foldmethod
        vim.wo[win].foldexpr = saved.foldexpr
        vim.wo[win].foldtext = saved.foldtext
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
    api.nvim_create_autocmd({ "BufWinLeave", "WinLeave" }, {
        group = group,
        callback = function()
            disable(api.nvim_get_current_win())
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
