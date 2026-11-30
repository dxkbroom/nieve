local root = vim.uv.cwd()
local spec = dofile(root .. "/.lazy.lua")[1]
vim.opt.runtimepath:prepend(spec.dir)
vim.cmd.filetype("on")
require(spec.main).setup(spec.opts)

-- Reproduce a later LspAttach handler binding K directly to the built-in hover.
vim.api.nvim_create_autocmd("LspAttach", {
    once = true,
    callback = function(event)
        vim.keymap.set("n", "K", vim.lsp.buf.hover, {
            buffer = event.buf,
            desc = "LSP Hover Documentation",
        })
    end,
})

local path = vim.fn.tempname() .. ".nv"
vim.cmd.edit(path)
assert(vim.bo.filetype == "nieve")
local buf = vim.api.nvim_get_current_buf()
local source = vim.fn.readfile(root .. "/examples/syntax/valid/labeled_call.nv")
vim.api.nvim_buf_set_lines(buf, 0, -1, false, source)

local tree = vim.treesitter.get_parser(buf, "nieve"):parse()[1]
assert(not tree:root():has_error(), tree:root():sexpr())
assert(vim.treesitter.highlighter.active[buf], "Tree-sitter highlighting did not start")

local client
assert(vim.wait(5000, function()
    client = vim.lsp.get_clients({ name = "nieve", bufnr = buf })[1]
    return client ~= nil
end), "Nieve LSP did not attach")
assert(vim.wait(1000, function()
    return vim.fn.maparg("K", "n", false, true).desc == "Nieve hover"
end), "Nieve did not pick up the built-in K mapping")

local params = {
    textDocument = { uri = vim.uri_from_bufnr(buf) },
    position = { line = 5, character = 4 },
}
local hover = assert(client:request_sync("textDocument/hover", params, 3000, buf))
assert(hover.result.contents.kind == "plaintext")
assert(hover.result.contents.value == "function identity(value input: Int) -> Int")
local definition = assert(client:request_sync("textDocument/definition", params, 3000, buf))
assert(definition.result.uri == params.textDocument.uri)
assert(definition.result.range.start.line == 0)
assert(definition.result.range.start.character == 9)

local function assert_hover(cursor, expected, title, capture, command)
    vim.api.nvim_win_set_cursor(0, cursor)
    if command then
        vim.cmd.NieveHover()
    else
        vim.api.nvim_feedkeys("K", "x", false)
    end
    local hover_window
    assert(vim.wait(3000, function()
        for _, win in ipairs(vim.api.nvim_list_wins()) do
            if vim.api.nvim_win_get_config(win).relative ~= "" then
                hover_window = win
                return true
            end
        end
        return false
    end), "hover did not open a floating window")
    local config = vim.api.nvim_win_get_config(hover_window)
    local popup = vim.api.nvim_win_get_buf(hover_window)
    local lines = vim.api.nvim_buf_get_lines(popup, 0, -1, false)
    assert(config.border[1] == "╭", vim.inspect(config.border))
    assert(config.title[1][1] == title, vim.inspect(config.title))
    assert(vim.deep_equal(lines, { "  " .. expected .. "  " }), vim.inspect(lines))
    assert(vim.wo[hover_window].winblend == 0)
    local marks = vim.api.nvim_buf_get_extmarks(popup, vim.api.nvim_create_namespace("nieve.hover"),
        0, -1, { details = true })
    assert(vim.iter(marks):any(function(mark) return mark[4].hl_group == capture end), vim.inspect(marks))
    vim.api.nvim_win_close(hover_window, true)
end

assert_hover({ 6, 4 }, "function identity(value input: Int) -> Int", " Function ", "@function.nieve")
assert_hover({ 2, 4 }, "value input: Int", " Parameter ", "@variable.parameter.nieve")

local completion = assert(client:request_sync("textDocument/completion", {
    textDocument = params.textDocument,
    position = { line = 1, character = 6 },
}, 3000, buf))
assert(#completion.result == 1 and completion.result[1].label == "input")

vim.api.nvim_buf_set_lines(buf, 5, 6, false, { "    identity(va" })
local labels = assert(client:request_sync("textDocument/completion", {
    textDocument = params.textDocument,
    position = { line = 5, character = 15 },
}, 3000, buf))
assert(labels.result[1].label == "value:", vim.inspect(labels.result))
local edit = labels.result[1].textEdit
assert(edit.newText == "value: ")
vim.lsp.util.apply_text_edits({ edit }, buf, client.offset_encoding)
assert(vim.api.nvim_buf_get_lines(buf, 5, 6, false)[1] == "    identity(value: ")

vim.api.nvim_buf_set_lines(buf, 5, 6, false, { "    identity(value: 42" })
assert(vim.wait(5000, function()
    local diagnostics = vim.diagnostic.get(buf)
    return #diagnostics == 1 and diagnostics[1].code == "nv::syntax::missing_token"
        and diagnostics[1].lnum == 5 and diagnostics[1].col == 22
end), vim.inspect(vim.diagnostic.get(buf)))
assert(vim.treesitter.get_parser(buf, "nieve"):parse()[1]:root():has_error())

vim.api.nvim_buf_set_lines(buf, 5, 6, false, { source[6] })
assert(vim.wait(5000, function() return #vim.diagnostic.get(buf) == 0 end), "diagnostic did not clear")
assert(vim.fn.filereadable(path) == 0, "the smoke test should exercise unsaved text")

local custom_hover = function() end
vim.api.nvim_create_autocmd("LspAttach", {
    once = true,
    callback = function(event)
        vim.keymap.set("n", "K", custom_hover, { buffer = event.buf, desc = "Custom K" })
    end,
})
vim.cmd("hide edit " .. vim.fn.fnameescape(vim.fn.tempname() .. ".nv"))
local custom_buf = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_lines(custom_buf, 0, -1, false, source)
assert(vim.wait(5000, function()
    return #vim.lsp.get_clients({ name = "nieve", bufnr = custom_buf }) == 1
end))
assert_hover({ 6, 4 }, "function identity(value input: Int) -> Int", " Function ", "@function.nieve", true)
assert(vim.fn.maparg("K", "n", false, true).callback == custom_hover, "custom K mapping was replaced")

print("Nieve highlighting, hover rendering, definition, completion, and unsaved diagnostics passed")
