local M = {}
local api = vim.api
local namespace = api.nvim_create_namespace("nieve.docs")
local buffers = {}
local command = { "nieve" }
local topics

local styles = {
    heading = "Title", strong = "Bold", emphasis = "Italic", strike = "@markup.strikethrough",
    link = "Underlined", guide = "Comment", callout = "DiagnosticInfo", code_title = "Title",
    line_number = "LineNr",
    code = "@markup.raw", inline_code = "@markup.raw", keyword = "@keyword.function.nieve", comment = "@comment.nieve",
    number = "@number.nieve", string = "@string.nieve", type = "@type.nieve", ["function"] = "@function.nieve",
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

local function has_render_markdown()
    return package.loaded["render-markdown"] ~= nil
        or pcall(require, "render-markdown")
end

local function resolve_topic_path(topic, link)
    local path = vim.fs.normalize(vim.fs.dirname(topic.path) .. "/" .. link:gsub("#.*$", ""))
    if not path:match("%.mdx?$") then
        path = path .. ".md"
    end
    return path
end

local function open_link(topic, link)
    if link:match("^https?://") then
        vim.ui.open(link)
        return
    end
    local path = resolve_topic_path(topic, link)
    read_index(function(index)
        for _, target in ipairs(index) do
            if target.path == path then
                M.open(target.id)
                return
            end
        end
        vim.notify("Nieve docs: unknown link " .. link, vim.log.levels.WARN)
    end)
end

local function follow_rendered_link(topic, line)
    local column = api.nvim_win_get_cursor(0)[2]
    for _, span in ipairs(line.spans or {}) do
        if span.link and span.start <= column and column < span["end"] then
            open_link(topic, span.link)
            return
        end
    end
end

local function follow_markdown_link(topic)
    local line = api.nvim_get_current_line()
    local column = api.nvim_win_get_cursor(0)[2] + 1
    for start_col, _, link, finish in line:gmatch("()%[([^%]]-)%]%(([^%)]-)%)()") do
        if start_col <= column and column < finish then
            open_link(topic, link)
            return
        end
    end
end

local function prepare_buffer(topic)
    local buf = buffers[topic.id]
    if not buf or not api.nvim_buf_is_valid(buf) then
        buf = api.nvim_create_buf(false, true)
        buffers[topic.id] = buf
        api.nvim_buf_set_name(buf, "nieve-docs://" .. topic.id)
        vim.bo[buf].bufhidden = "hide"
    end
    return buf
end

local function show_window(buf)
    local win = vim.fn.bufwinid(buf)
    if win ~= -1 then
        api.nvim_set_current_win(win)
    else
        if vim.bo.filetype ~= "nieve_docs" and vim.bo.filetype ~= "markdown" then
            vim.cmd("botright split")
        end
        api.nvim_win_set_buf(0, buf)
    end
    vim.wo.wrap = true
    vim.wo.linebreak = true
end

local function show_markdown(page)
    local topic = page.topic
    local buf = prepare_buffer(topic)
    local markdown = page.markdown or ""
    vim.bo[buf].modifiable = true
    api.nvim_buf_set_lines(buf, 0, -1, false, vim.split(markdown, "\n", { plain = true }))
    api.nvim_buf_clear_namespace(buf, namespace, 0, -1)
    show_window(buf)
    vim.bo[buf].filetype = "markdown"
    vim.bo[buf].modifiable = false
    vim.keymap.set("n", "gf", function()
        follow_markdown_link(topic)
    end, { buffer = buf, desc = "Follow reference link" })
    vim.keymap.set("n", "q", "<cmd>close<cr>", { buffer = buf, desc = "Close Nieve reference" })
    pcall(function()
        require("render-markdown").buf_enable()
    end)
end

local function show_spans(page)
    local topic = page.topic
    local buf = prepare_buffer(topic)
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
    vim.bo[buf].filetype = "nieve_docs"
    vim.bo[buf].modifiable = false
    vim.keymap.set("n", "gf", function()
        follow_rendered_link(topic, page.lines[api.nvim_win_get_cursor(0)[1]])
    end, { buffer = buf, desc = "Follow reference link" })
    vim.keymap.set("n", "q", "<cmd>close<cr>", { buffer = buf, desc = "Close Nieve reference" })
    show_window(buf)
end

local function show(page)
    if has_render_markdown() and type(page.markdown) == "string" then
        show_markdown(page)
    else
        show_spans(page)
    end
end

local function pick_topic(index, on_choice)
    local snacks_ok, snacks = pcall(require, "snacks")
    if snacks_ok and snacks.picker and snacks.picker.select then
        snacks.picker.select(index, {
            prompt = "Nieve reference",
            format_item = function(item) return item.title .. "  " .. item.id end,
        }, on_choice)
        return
    end
    vim.ui.select(index, {
        prompt = "Nieve reference",
        format_item = function(item) return item.title .. "  " .. item.id end,
    }, on_choice)
end

function M.open(topic)
    if topic and topic ~= "" then
        read({ "ref", topic }, show)
    else
        read_index(function(index)
            pick_topic(index, function(item)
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
