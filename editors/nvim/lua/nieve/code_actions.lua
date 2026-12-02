local M = {}
local api = vim.api
local namespace = api.nvim_create_namespace("nieve.code_actions")
local selector
local enabled

function M.setup(value)
    enabled = value
end

local function preview(item, buf)
    local client = item.ctx and vim.lsp.get_client_by_id(item.ctx.client_id)
    local action = item.action
    if not client or client.name ~= "nieve" or item.ctx.bufnr ~= buf
        or not action or action.kind ~= "quickfix" or action.disabled
    then
        return
    end

    -- Today's Nieve quick fixes are single insertions into the current file.
    -- Delegate other workspace edits to the editor's usual selector.
    local changes = action.edit and action.edit.changes
    local edits = changes and changes[vim.uri_from_bufnr(buf)]
    if not edits or #edits ~= 1 or vim.tbl_count(changes) ~= 1 or action.edit.documentChanges then
        return
    end
    local edit = edits[1]
    local start = edit.range.start
    if not vim.deep_equal(start, edit.range["end"]) then
        return
    end

    local original = api.nvim_buf_get_lines(buf, start.line, start.line + 1, false)[1]
    if not original then
        return
    end
    local col = vim.str_byteindex(original, client.offset_encoding, start.character, false)
    local inserted = edit.newText:gsub("\r\n", "\n")
    local single_line = inserted:gsub("\n+$", "")
    if single_line:find("\n", 1, true) then
        return
    end
    local line = original:sub(1, col) .. single_line
    if inserted == single_line then
        line = line .. original:sub(col + 1)
    end

    return {
        location = vim.fn.fnamemodify(api.nvim_buf_get_name(buf), ":t") .. " · line " .. (start.line + 1),
        line = vim.fn.strtrans(line),
    }
end

local function show(items, opts, on_choice)
    local source_win = api.nvim_get_current_win()
    local source_buf = api.nvim_win_get_buf(source_win)
    local choices, selected, width = {}, 1, 0
    local preferred = false
    for index, item in ipairs(items) do
        local edit = preview(item, source_buf)
        if not edit then
            return false
        end
        edit.title = opts.format_item(item)
        choices[index] = edit
        width = math.max(width, vim.fn.strdisplaywidth(edit.title) + 4,
            vim.fn.strdisplaywidth(edit.location) + 4, vim.fn.strdisplaywidth(edit.line) + 4)
        if item.action.isPreferred and not preferred then
            selected, preferred = index, true
        end
    end

    local rows = math.min(#choices, 5)
    local keys = #choices == 1 and " ↵ Apply   Esc Close" or " ↑↓ Move   ↵ Apply   Esc Close"
    local longest_footer = #choices > rows and keys .. ("   %d/%d"):format(#choices, #choices) or keys
    width = math.max(width, vim.fn.strdisplaywidth(longest_footer) + 1)
    if width + 2 > vim.o.columns then
        return false
    end
    local height = rows + 4
    local config = vim.lsp.util.make_floating_popup_options(width, height, {
        anchor_bias = "below",
        border = "rounded",
        title = #items == 1 and " Quick fix " or " Quick fixes ",
        title_pos = "left",
        -- Include the border in the horizontal fit check.
        offset_x = 2,
    })
    if config.height ~= height then
        return false
    end
    config.col = config.col - 2
    local cursor = api.nvim_win_get_cursor(source_win)
    local tick = api.nvim_buf_get_changedtick(source_buf)
    local buf = api.nvim_create_buf(false, true)
    vim.bo[buf].bufhidden = "wipe"
    local win = api.nvim_open_win(buf, true, config)
    vim.wo[win].winhighlight = "NormalFloat:Pmenu,FloatBorder:Comment,FloatTitle:Title"
    vim.wo[win].winblend = 0
    vim.wo[win].wrap = false

    local function draw()
        local first = math.max(1, selected - rows + 1)
        local lines = {}
        for index = first, first + rows - 1 do
            lines[#lines + 1] = (index == selected and " › " or "   ") .. choices[index].title
        end
        local choice = choices[selected]
        lines[rows + 1] = ""
        lines[rows + 2] = "   " .. choice.location
        lines[rows + 3] = " + " .. choice.line
        lines[rows + 4] = keys
        if #choices > rows then
            lines[rows + 4] = keys .. ("   %d/%d"):format(selected, #choices)
        end
        vim.bo[buf].modifiable = true
        api.nvim_buf_set_lines(buf, 0, -1, false, lines)
        vim.bo[buf].modifiable = false
        api.nvim_buf_clear_namespace(buf, namespace, 0, -1)
        for row, group in pairs({
            [selected - first] = "PmenuSel",
            [rows + 1] = "Comment",
            [rows + 2] = "DiffAdd",
            [rows + 3] = "Comment",
        }) do
            api.nvim_buf_set_extmark(buf, namespace, row, 0, {
                line_hl_group = group,
            })
        end
        api.nvim_win_set_cursor(win, { selected - first + 1, 0 })
    end

    local finished = false
    local function finish(apply)
        if finished then
            return
        end
        finished = true
        if api.nvim_win_is_valid(win) then
            api.nvim_win_close(win, true)
        end
        if apply and api.nvim_get_current_win() == source_win
            and api.nvim_get_current_buf() == source_buf
            and api.nvim_buf_get_changedtick(source_buf) == tick
            and vim.deep_equal(api.nvim_win_get_cursor(source_win), cursor)
            and vim.lsp.get_client_by_id(items[selected].ctx.client_id)
        then
            on_choice(items[selected], selected)
        else
            on_choice(nil, nil)
        end
    end

    local function move(delta)
        selected = (selected + delta - 1) % #choices + 1
        draw()
    end
    local down = function() move(1) end
    local up = function() move(-1) end
    local cancel = function() finish(false) end
    for key, callback in pairs({
        ["<Down>"] = down, j = down,
        ["<Up>"] = up, k = up,
        ["<Esc>"] = cancel, q = cancel,
        ["<CR>"] = function() finish(true) end,
    }) do
        vim.keymap.set("n", key, callback, { buffer = buf })
    end
    api.nvim_create_autocmd("WinLeave", {
        buffer = buf,
        once = true,
        callback = function() vim.schedule(function() finish(false) end) end,
    })
    draw()
    return true
end

function M.attach(event)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not enabled or not client or client.name ~= "nieve" or vim.ui.select == selector then
        return
    end
    local fallback = vim.ui.select
    selector = function(items, opts, on_choice)
        if enabled and opts and opts.kind == "codeaction" and opts.format_item and #items > 0
            and show(items, opts, on_choice)
        then
            return
        end
        return fallback(items, opts, on_choice)
    end
    vim.ui.select = selector
end

return M
