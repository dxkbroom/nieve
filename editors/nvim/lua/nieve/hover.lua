local M = {}
local api = vim.api
local namespace = api.nvim_create_namespace("nieve.hover")
local padding = "  "

local function highlight_code(buf, snippet, lines, source_row, preview_row, prefix, shift)
    if not vim.treesitter.language.add("nieve") then
        return
    end
    local query = vim.treesitter.query.get("nieve", "highlights")
    if not query then
        return
    end

    local tree = vim.treesitter.get_string_parser(snippet, "nieve"):parse()[1]
    for id, node in query:iter_captures(tree:root(), snippet) do
        local row, col, end_row, end_col = node:range()
        local line = lines[row + 1 - source_row]
        local start = row == source_row and (prefix or 0) or 0
        if row == source_row and shift then
            col, end_col = col + shift, end_col + shift
        end
        if line and row == end_row and col >= start and end_col <= #line then
            api.nvim_buf_set_extmark(buf, namespace, preview_row + row - source_row, col + #padding, {
                end_col = end_col + #padding,
                hl_group = "@" .. query.captures[id] .. ".nieve",
            })
        end
    end
end

local function open_preview(lines, title)
    local padded = vim.tbl_map(function(line)
        return padding .. line .. padding
    end, lines)
    local buf, win = vim.lsp.util.open_floating_preview(padded, nil, {
        border = "rounded",
        title = title,
        title_pos = "left",
        max_width = 76,
        max_height = 12,
        focusable = false,
    })
    vim.wo[win].winhighlight = "Normal:Pmenu,NormalFloat:Pmenu,FloatBorder:Comment,FloatTitle:Title"
    vim.wo[win].winblend = 0
    return buf
end

local function preview_signature(signature)
    if signature:match("^type parameter ") then
        open_preview({ signature }, " Type parameter ")
        return
    end
    local is_function = signature:match("^function%f[^%w_]") ~= nil
        or signature:match("^pub%s+function%f[^%w_]") ~= nil
    local is_local = signature:match("^let ") ~= nil
        or signature:match("^var ") ~= nil
        or signature:match("^const ") ~= nil
    if signature:match("^struct ") or signature:match("^pub struct ") then
        local lines = vim.split(signature, "\n", { plain = true })
        local buf = open_preview(lines, " Struct ")
        highlight_code(buf, signature, lines, 0, 0)
        return
    end
    local name = signature:match("^([%a_][%w_]*)%(")
    if name then
        local lines = vim.split(signature, "\n", { plain = true })
        local buf = open_preview(lines, " Initializer ")
        local snippet = "struct Preview {\ninit" .. signature:sub(#name + 1) .. " {}\n}"
        highlight_code(buf, snippet, lines, 1, 0, #name, #name - #"init")
        api.nvim_buf_set_extmark(buf, namespace, 0, #padding, {
            end_col = #padding + #name,
            hl_group = "@type.nieve",
        })
        return
    end
    local lines = vim.split(signature, "\n", { plain = true })
    local title = is_function and " Function " or (is_local and " Local binding " or " Parameter ")
    local buf = open_preview(lines, title)
    -- Parse a complete function for highlighting, then show only the signature fragment.
    local snippet = is_function and (signature .. " { 0 }")
        or (is_local and ("function hover() -> Unit {\n" .. signature .. " = 0;\n}")
            or ("function hover(\n" .. signature .. "\n) -> Unit { 0 }"))
    highlight_code(buf, snippet, lines, is_function and 0 or 1, 0)
end

local function preview_reference(markdown)
    local summary, example = markdown:match("^(.-)\n\n```nieve\n(.-)\n```$")
    if not summary then
        open_preview(vim.split(markdown, "\n", { plain = true }), " Syntax reference ")
        return
    end
    local intrinsic = summary:match("^%*%*Intrinsic%*%*\n\n") ~= nil
    local operation = summary:match("^%*%*Operation%*%*") ~= nil
    local declaration = summary:match("^%*%*Declaration%*%*") ~= nil
    local builtin = summary:match("^%*%*Built%-in type%*%*\n\n") ~= nil
    summary = summary:gsub("^%*%*Intrinsic%*%*\n\n", "")
    summary = summary:gsub("^%*%*Built%-in type%*%*\n\n", "")
    summary = summary:gsub("^%*%*Operation%*%*\n\n", "")
    summary = summary:gsub("^%*%*Declaration%*%*\n\n", "")
    local lines = vim.split(summary:gsub("`([^`]+)`", "%1"), "\n", { plain = true })
    lines[#lines + 1] = ""
    local preview_row = #lines
    local code = vim.split(example, "\n", { plain = true })
    vim.list_extend(lines, code)
    if builtin then
        local buf = open_preview(lines, " Built-in type ")
        highlight_code(buf, "function preview() ->\n" .. example .. "\n{}", code, 1, preview_row)
    else
        local title = operation and " Operation " or declaration and " Declaration "
            or intrinsic and " Intrinsic " or " Syntax reference "
        local buf = open_preview(lines, title)
        local callable = intrinsic or ((operation or declaration) and not example:match("[;}]%s*$"))
        highlight_code(buf, callable and (example .. " {}") or example, code, 0, preview_row)
    end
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
        local contents = result and result.contents
        if type(contents) ~= "table" or type(contents.value) ~= "string" or contents.value == "" then
            vim.notify("No Nieve hover information", vim.log.levels.INFO)
        elseif contents.kind == "markdown" then
            preview_reference(contents.value)
        else
            preview_signature(contents.value)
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
