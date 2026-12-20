local M = {}
local fences

local function fence_options(info)
    local title, numbered = "nieve", false
    local rest = vim.trim(info):sub(#"nieve" + 1)
    while vim.trim(rest) ~= "" do
        local filename, tail = rest:match('^%s*title="([^"]*)"(.*)$')
        if filename then
            title, rest = filename, tail
        else
            tail = rest:match("^%s*line%-numbers%f[%s%z](.*)$")
            if not tail then
                return
            end
            numbered, rest = true, tail
        end
    end
    return title, numbered
end

function M.render(context)
    fences = fences or vim.treesitter.query.parse("markdown", [[
        ((fenced_code_block
          . (fenced_code_block_delimiter) @opening
          (info_string (language) @_language) @info
          (fenced_code_block_delimiter) @closing .)
          (#eq? @_language "nieve"))
    ]])
    local marks = {}
    local function add(row, col, opts)
        marks[#marks + 1] = { start_row = row, start_col = col, conceal = true, opts = opts }
    end

    for _, match in fences:iter_matches(context.root, context.buf) do
        local nodes = {}
        for id, captures in pairs(match) do
            nodes[fences.captures[id]] = captures[1]
        end
        local title, numbered = fence_options(vim.treesitter.get_node_text(nodes.info, context.buf))
        if title then
            local first, col = nodes.opening:range()
            local last, close_col, _, close_end = nodes.closing:range()
            local _, _, _, info_end = nodes.info:range()
            add(first, col, {
                end_col = info_end, conceal = "",
                virt_text = { { "  ┌ ", "Comment" }, { title, "Title" } },
                virt_text_pos = "inline",
            })
            local digits = #tostring(last - first - 1)
            for row = first + 1, last - 1 do
                local gutter = { { "  │ ", "Comment" } }
                if numbered then
                    gutter[2] = { string.format("%" .. digits .. "d", row - first), "LineNr" }
                    gutter[3] = { " │ ", "Comment" }
                end
                -- Override Markdown's raw block color while leaving injected tokens visible.
                add(row, col, {
                    end_row = row + 1, end_col = 0, hl_group = "Normal", priority = 95,
                    virt_text = gutter, virt_text_pos = "inline",
                })
            end
            add(last, close_col, {
                end_col = close_end, conceal = "",
                virt_text = { { "  └", "Comment" } },
                virt_text_pos = "inline",
            })
        end
    end
    return marks
end

-- Neovim sizes Markdown floats from their raw text. Include the inline fence
-- decorations in that calculation, since they occupy screen cells too.
function M.preview_width(lines)
    local width = 0
    for _, line in ipairs(lines) do
        width = math.max(width, vim.fn.strdisplaywidth(line))
    end
    local text = table.concat(lines, "\n")
    local root = vim.treesitter.get_string_parser(text, "markdown"):parse()[1]:root()
    for _, mark in ipairs(M.render({ buf = text, root = root })) do
        local opts = mark.opts
        local line = lines[mark.start_row + 1]
        local chunks = vim.tbl_map(function(chunk) return chunk[1] end, opts.virt_text)
        local tail = opts.conceal ~= nil and opts.end_col or mark.start_col
        local rendered = line:sub(1, mark.start_col) .. table.concat(chunks) .. line:sub(tail + 1)
        width = math.max(width, vim.fn.strdisplaywidth(rendered))
    end
    return width
end

return M
