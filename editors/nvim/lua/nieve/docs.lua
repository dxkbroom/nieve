local M = {}
local api = vim.api
local namespace = api.nvim_create_namespace("nieve.docs")
local buffers = {}
local command = { "nieve" }
local topics

local styles = {
    heading = "Title", strong = "Bold", emphasis = "Italic", strike = "@markup.strikethrough",
    link = "Underlined", guide = "Comment", callout = "DiagnosticInfo", code_title = "Title",
    code = "@markup.raw", keyword = "@keyword.function.nieve", comment = "@comment.nieve",
    number = "@number.nieve", type = "@type.nieve", ["function"] = "@function.nieve",
    parameter = "@variable.parameter.nieve",
}

local function start(args, callback)
    local argv = vim.list_extend(vim.deepcopy(command), { "docs", "--format", "json" })
    vim.list_extend(argv, args)
    return vim.system(argv, { text = true, timeout = 3000 }, callback)
end

local function decode(result)
    if result.code ~= 0 then
        return nil, vim.trim(result.stderr or "")
    end
    local ok, payload = pcall(vim.json.decode, result.stdout)
    if not ok or type(payload) ~= "table" then
        return nil, "invalid JSON from nieve docs"
    end
    return payload
end

local function read(args, consume)
    local ok, error_message = pcall(start, args, vim.schedule_wrap(function(result)
        local payload, error_text = decode(result)
        if payload then
            consume(payload)
        else
            vim.notify("Nieve docs: " .. error_text, vim.log.levels.WARN)
        end
    end))
    if not ok then
        vim.notify("Nieve docs: " .. tostring(error_message), vim.log.levels.WARN)
    end
end

local function read_index(consume)
    if topics then
        consume(topics)
        return
    end
    read({ "list" }, function(index)
        topics = index.topics
        consume(topics)
    end)
end

local function follow_link(topic, line)
    local column = api.nvim_win_get_cursor(0)[2]
    for _, span in ipairs(line.spans) do
        if span.link and span.start <= column and column < span["end"] then
            local link = span.link
            if link:match("^https?://") then
                vim.ui.open(link)
                return
            end
            local path = vim.fs.normalize(vim.fs.dirname(topic.path) .. "/" .. link:gsub("#.*$", ""))
            read_index(function(index)
                for _, target in ipairs(index) do
                    if target.path == path then
                        M.open(target.id)
                        return
                    end
                end
                vim.notify("Nieve docs: unknown link " .. link, vim.log.levels.WARN)
            end)
            return
        end
    end
end

local function show(page)
    local topic = page.topic
    local buf = buffers[topic.id]
    if not buf or not api.nvim_buf_is_valid(buf) then
        buf = api.nvim_create_buf(false, true)
        buffers[topic.id] = buf
        api.nvim_buf_set_name(buf, "nieve-docs://" .. topic.id)
        vim.bo[buf].bufhidden = "hide"
        vim.bo[buf].filetype = "nieve_docs"
    end
    vim.bo[buf].modifiable = true
    api.nvim_buf_set_lines(buf, 0, -1, false, vim.tbl_map(function(line) return line.text end, page.lines))
    api.nvim_buf_clear_namespace(buf, namespace, 0, -1)
    for index, line in ipairs(page.lines) do
        for _, span in ipairs(line.spans) do
            local group = styles[span.role]
            if group then
                api.nvim_buf_set_extmark(buf, namespace, index - 1, span.start, {
                    end_col = span["end"], hl_group = group,
                })
            end
        end
    end
    vim.bo[buf].modifiable = false
    vim.keymap.set("n", "gf", function()
        follow_link(topic, page.lines[api.nvim_win_get_cursor(0)[1]])
    end, { buffer = buf, desc = "Follow reference link" })
    vim.keymap.set("n", "q", "<cmd>close<cr>", { buffer = buf, desc = "Close Nieve reference" })

    local win = vim.fn.bufwinid(buf)
    if win ~= -1 then
        api.nvim_set_current_win(win)
    else
        if vim.bo.filetype ~= "nieve_docs" then
            vim.cmd("botright split")
        end
        api.nvim_win_set_buf(0, buf)
    end
    vim.wo.wrap = true
    vim.wo.linebreak = true
end

function M.open(topic)
    if topic and topic ~= "" then
        read({ topic }, show)
    else
        read_index(function(index)
            vim.ui.select(index, {
                prompt = "Nieve reference",
                format_item = function(item) return item.title .. "  " .. item.id end,
            }, function(item)
                if item then M.open(item.id) end
            end)
        end)
    end
end

local function complete(prefix)
    if not topics then
        local ok, result = pcall(function() return start({ "list" }):wait() end)
        local index = ok and decode(result)
        if not index then return {} end
        topics = index.topics
    end
    local matches = {}
    for _, item in ipairs(topics) do
        for _, name in ipairs(vim.list_extend({ item.id }, item.aliases)) do
            if vim.startswith(name, prefix) then matches[#matches + 1] = name end
        end
    end
    return matches
end

function M.setup(docs_cmd, lsp_cmd)
    if docs_cmd then
        command = vim.deepcopy(docs_cmd)
    elseif lsp_cmd and lsp_cmd[#lsp_cmd - 1] == "lsp" and lsp_cmd[#lsp_cmd] == "start" then
        command = vim.list_slice(lsp_cmd, 1, #lsp_cmd - 2)
    else
        command = { "nieve" }
    end
    topics = nil
    api.nvim_create_user_command("NieveDocs", function(args) M.open(args.args) end, {
        nargs = "?", complete = complete, desc = "Browse the embedded Nieve reference",
    })
end

return M
