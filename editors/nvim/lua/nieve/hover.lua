local M = {}
local api = vim.api
local namespace = api.nvim_create_namespace("nieve.hover")
local padding = "  "

local function highlight_signature(buf, signature, lines, is_function)
    if not vim.treesitter.language.add("nieve") then
        return
    end
    local query = vim.treesitter.query.get("nieve", "highlights")
    if not query then
        return
    end

    -- The parser expects a complete function. Parse the fragment with synthetic
    -- surrounding syntax and apply only captures inside the original signature.
    local snippet = is_function and (signature .. " { 0 }")
        or ("function hover(\n" .. signature .. "\n) -> Unit { 0 }")
    local row_offset = is_function and 0 or 1
    local tree = vim.treesitter.get_string_parser(snippet, "nieve"):parse()[1]
    for id, node in query:iter_captures(tree:root(), snippet) do
        local row, col, end_row, end_col = node:range()
        local line = lines[row + 1 - row_offset]
        if line and row == end_row and end_col <= #line then
            api.nvim_buf_set_extmark(buf, namespace, row - row_offset, col + #padding, {
                end_col = end_col + #padding,
                hl_group = "@" .. query.captures[id] .. ".nieve",
            })
        end
    end
end

local function preview(signature)
    local is_function = signature:match("^function%f[^%w_]") ~= nil
    local lines = vim.split(signature, "\n", { plain = true })
    local padded = vim.tbl_map(function(line)
        return padding .. line .. padding
    end, lines)

    local buf, win = vim.lsp.util.open_floating_preview(padded, nil, {
        border = "rounded",
        title = is_function and " Function " or " Parameter ",
        title_pos = "left",
        max_width = 76,
        max_height = 12,
        focusable = false,
    })
    vim.wo[win].winhighlight = "Normal:Pmenu,NormalFloat:Pmenu,FloatBorder:Comment,FloatTitle:Title"
    vim.wo[win].winblend = 0
    highlight_signature(buf, signature, lines, is_function)
end

local function show()
    local win = api.nvim_get_current_win()
    local buf = api.nvim_win_get_buf(win)
    local client = vim.lsp.get_clients({ bufnr = buf, name = "nieve" })[1]
    if not client then
        return
    end

    local cursor = api.nvim_win_get_cursor(win)
    local tick = api.nvim_buf_get_changedtick(buf)
    local params = vim.lsp.util.make_position_params(win, client.offset_encoding)
    client:request("textDocument/hover", params, function(err, result)
        if api.nvim_get_current_win() ~= win or api.nvim_win_get_buf(win) ~= buf
            or api.nvim_buf_get_changedtick(buf) ~= tick
            or not vim.deep_equal(api.nvim_win_get_cursor(win), cursor)
        then
            return
        end
        if err then
            vim.notify(err.message, vim.log.levels.WARN)
            return
        end
        local signature = result and result.contents and result.contents.value
        if type(signature) == "string" and signature ~= "" then
            preview(signature)
        else
            vim.notify("No Nieve hover information", vim.log.levels.INFO)
        end
    end, buf)
end

function M.attach(event)
    local client = vim.lsp.get_client_by_id(event.data.client_id)
    if not client or client.name ~= "nieve" then
        return
    end
    local buf = event.buf
    api.nvim_buf_create_user_command(buf, "NieveHover", show, { desc = "Show Nieve hover" })

    -- Let other LspAttach handlers install their mappings before inspecting K.
    vim.schedule(function()
        if not api.nvim_buf_is_valid(buf) then
            return
        end
        local mapping = api.nvim_buf_call(buf, function()
            return vim.fn.maparg("K", "n", false, true)
        end)
        if not mapping.lhs or mapping.callback == vim.lsp.buf.hover
            or mapping.desc == "vim.lsp.buf.hover()"
        then
            vim.keymap.set("n", "K", show, { buffer = buf, desc = "Nieve hover" })
        end
    end)
end

return M
