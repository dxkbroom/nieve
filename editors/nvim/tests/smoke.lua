local root = vim.uv.cwd()
local spec = dofile(root .. "/.lazy.lua")[1]
-- Keep user-installed queries, which may require plugins, out of the smoke test.
for _, path in ipairs({ vim.fn.stdpath("config"), vim.fn.stdpath("data") .. "/site" }) do
    vim.opt.runtimepath:remove({ path, path .. "/after" })
end
vim.opt.runtimepath:prepend(spec.dir)
vim.cmd.filetype("on")
vim.cmd.syntax("enable")
local default_select = vim.ui.select
vim.ui.select = function(items, opts, on_choice)
    assert(not opts or opts.kind ~= "codeaction", "code action fell back to the default prompt")
    return default_select(items, opts, on_choice)
end
require(spec.main).setup(spec.opts)

local markdown_buf = vim.api.nvim_create_buf(false, true)
vim.api.nvim_buf_set_lines(markdown_buf, 0, -1, false,
    vim.fn.readfile(root .. "/copos/nv/docs/reference/syntax/function.md"))
assert(vim.treesitter.language.inspect("nieve"), "Nieve parser should be available before opening a .nv file")
local markdown_tree = vim.treesitter.get_parser(markdown_buf, "markdown"):parse()[1]
local fence_marks = require("nieve.markdown").render({ buf = markdown_buf, root = markdown_tree:root() })
assert(#fence_marks >= 5 and fence_marks[1].opts.virt_text[2][1] == "identity.nv")
for number = 1, 3 do
    assert(fence_marks[number + 1].opts.virt_text[2][1] == tostring(number))
end
vim.api.nvim_buf_delete(markdown_buf, { force = true })

require(spec.main).docs("function")
assert(vim.wait(3000, function() return vim.bo.filetype == "nieve_docs" end), "reference buffer did not open")
assert(#vim.lsp.get_clients({ bufnr = 0 }) == 0)
assert(not vim.bo.modifiable)
local document = vim.api.nvim_buf_get_lines(0, 0, -1, false)
assert(document[1] == "Function declarations")
local docs_ns = vim.api.nvim_create_namespace("nieve.docs")
local docs_marks = vim.api.nvim_buf_get_extmarks(0, docs_ns, 0, -1, { details = true })
assert(vim.iter(docs_marks):any(function(mark) return mark[4].hl_group == "@function.nieve" end))
for line, text in ipairs(document) do
    local link = text:find("function parameters", 1, true)
    if link then
        vim.api.nvim_win_set_cursor(0, { line, link - 1 })
        vim.api.nvim_feedkeys("gf", "x", false)
        break
    end
end
assert(vim.wait(3000, function() return vim.fn.getline(1) == "Function parameters" end), "reference link did not open")
vim.cmd.close()

local original_select = vim.ui.select
vim.ui.select = function(items, _, select)
    select(vim.iter(items):find(function(item) return item.id == "cli::lsp::hover" end))
end
vim.cmd.NieveDocs()
assert(vim.wait(3000, function() return vim.fn.getline(1) == "Hover in Neovim" end), "topic picker did not open")
vim.ui.select = original_select
assert(vim.fn.search("function declaration reference", "cw") > 0)
vim.api.nvim_feedkeys("gf", "x", false)
assert(vim.wait(3000, function() return vim.fn.getline(1) == "Function declarations" end), "cross-copo link did not open")
vim.cmd.close()

-- Reproduce a later LspAttach handler binding K directly to the built-in hover.
vim.api.nvim_create_autocmd("LspAttach", {
    once = true,
    callback = function(event)
        vim.keymap.set("n", "K", vim.lsp.buf.hover, {
            buffer = event.buf,
            desc = "LSP Hover Documentation",
        })
        vim.lsp.inlay_hint.enable(false, { bufnr = event.buf })
    end,
})

local path = vim.fn.tempname() .. ".nv"
vim.o.foldlevelstart = 0
vim.cmd.edit(path)
assert(vim.bo.filetype == "nieve")
assert(vim.bo.commentstring == "// %s")
local buf = vim.api.nvim_get_current_buf()
local source = vim.fn.readfile(root .. "/examples/syntax/valid/function_syntax.nv")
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
assert(hover.result.contents.value == "fn identity(value input: Int) -> Int")
local definition = assert(client:request_sync("textDocument/definition", params, 3000, buf))
assert(definition.result.uri == params.textDocument.uri)
assert(definition.result.range.start.line == 0)
assert(definition.result.range.start.character == 3)

vim.api.nvim_win_set_cursor(0, { 6, 13 })
vim.lsp.buf.definition()
assert(vim.wait(3000, function()
    return vim.deep_equal(vim.api.nvim_win_get_cursor(0), { 1, 12 })
end), "go-to-definition on value did not jump to the declared label")
assert(vim.api.nvim_get_current_buf() == buf)

assert(client:supports_method("textDocument/documentHighlight"))
assert(client:supports_method("textDocument/foldingRange"))
assert(client:supports_method("textDocument/selectionRange"))

local highlights = assert(client:request_sync("textDocument/documentHighlight", params, 3000, buf))
assert(vim.iter(highlights.result):any(function(item) return item.kind == 3 end),
    vim.inspect(highlights.result))
assert(vim.iter(highlights.result):any(function(item) return item.kind == 2 end),
    vim.inspect(highlights.result))
vim.api.nvim_win_set_cursor(0, { 6, 4 })
vim.lsp.buf.document_highlight()
assert(vim.wait(3000, function()
    local marks = vim.api.nvim_buf_get_extmarks(buf, -1, 0, -1, { details = true })
    return vim.iter(marks):any(function(mark) return mark[4].hl_group == "LspReferenceWrite" end)
        and vim.iter(marks):any(function(mark) return mark[4].hl_group == "LspReferenceRead" end)
end), "document highlights were not applied")
vim.lsp.buf.clear_references()

assert(vim.wo.foldmethod == "expr", vim.wo.foldmethod)
assert(vim.wo.foldexpr == "v:lua.vim.lsp.foldexpr()", vim.wo.foldexpr)
assert(vim.wait(3000, function() return vim.fn.foldlevel(1) > 0 end), "LSP folds did not load")
assert(vim.fn.foldclosed(1) == -1, "Nieve opened with a folded function")
vim.cmd("1foldclose")
assert(vim.fn.foldclosed(1) == 1, "manual folding is unavailable")
vim.cmd("1foldopen")
local scratch = vim.api.nvim_create_buf(false, true)
vim.api.nvim_win_set_buf(0, scratch)
assert(vim.wo.foldmethod == "manual", "folding leaked into a non-Nieve buffer")
assert(vim.wo.foldlevel == 0, "Nieve foldlevel leaked into a non-Nieve buffer")
vim.api.nvim_win_set_buf(0, buf)
assert(vim.wo.foldmethod == "expr", "folding was not restored for the Nieve buffer")
vim.api.nvim_buf_delete(scratch, { force = true })
local folds = assert(client:request_sync("textDocument/foldingRange", {
    textDocument = params.textDocument,
}, 3000, buf))
assert(vim.iter(folds.result):any(function(range) return range.kind == "region" end),
    vim.inspect(folds.result))

local selection = assert(client:request_sync("textDocument/selectionRange", {
    textDocument = params.textDocument,
    positions = { { line = 0, character = 4 } },
}, 3000, buf))
assert(selection.result[1].range.start.character == 3, vim.inspect(selection.result))
assert(selection.result[1].parent ~= nil, vim.inspect(selection.result))
assert(vim.fn.maparg("<C-Space>", "n", false, true).desc == "Expand Nieve selection range")
assert(vim.fn.maparg("<C-Backspace>", "n", false, true).desc == "Shrink Nieve selection range")

local filter = { bufnr = buf }
assert(vim.lsp.inlay_hint.is_enabled(filter), "the project Lazy spec should enable Nieve hints")
vim.cmd.NieveInlayHints()
assert(not vim.lsp.inlay_hint.is_enabled(filter))
vim.cmd.NieveInlayHints()
assert(vim.lsp.inlay_hint.is_enabled(filter))
local hint_positions = {
    { line = 5, character = source[6]:find("42", 1, true) - 1 },
    { line = 32, character = source[33]:find("echo(", 1, true) - 1 },
    { line = 32, character = source[33]:find("constant()", 1, true) - 1 },
    { line = 34, character = source[35]:find("take_positional(", 1, true) - 1 },
    { line = 34, character = source[35]:find("7", 1, true) - 1 },
}
assert(vim.wait(3000, function()
    local hints = vim.lsp.inlay_hint.get(filter)
    return vim.iter(hint_positions):all(function(position)
        return vim.iter(hints):any(function(item)
            local hint = item.inlay_hint
            return hint.label == "Int" and hint.kind == 1 and hint.paddingRight
                and vim.deep_equal(hint.position, position)
        end)
    end)
end), vim.inspect(vim.lsp.inlay_hint.get(filter)))
local outside = assert(client:request_sync("textDocument/inlayHint", {
    textDocument = params.textDocument,
    range = { start = { line = 0, character = 0 }, ["end"] = { line = 1, character = 0 } },
}, 3000, buf))
assert(#outside.result == 0, vim.inspect(outside.result))
vim.cmd.NieveInlayHints()
assert(not vim.lsp.inlay_hint.is_enabled(filter))

local function hover_window_at(cursor, command)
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
    return hover_window
end

local function assert_hover(cursor, expected, title, capture, command, markdown)
    local hover_window = hover_window_at(cursor, command)
    local config = vim.api.nvim_win_get_config(hover_window)
    local popup = vim.api.nvim_win_get_buf(hover_window)
    local lines = vim.api.nvim_buf_get_lines(popup, 0, -1, false)
    assert(config.border[1] == "╭", vim.inspect(config.border))
    assert(config.title[1][1] == title, vim.inspect(config.title))
    if markdown then
        assert(table.concat(lines, "\n"):find(expected, 1, true), vim.inspect(lines))
        assert(vim.wo[hover_window].conceallevel == 2)
    else
        local expected_lines = vim.tbl_map(function(line) return "  " .. line .. "  " end,
            vim.split(expected, "\n", { plain = true }))
        assert(vim.deep_equal(lines, expected_lines), vim.inspect(lines))
    end
    assert(vim.wo[hover_window].winblend == 0)
    local marks = vim.api.nvim_buf_get_extmarks(popup, vim.api.nvim_create_namespace("nieve.hover"),
        0, -1, { details = true })
    assert(vim.iter(marks):any(function(mark) return mark[4].hl_group == capture end), vim.inspect(marks))
    vim.api.nvim_win_close(hover_window, true)
end

assert_hover({ 6, 4 }, "fn identity(value input: Int) -> Int", " Function ", "@function.nieve")
assert_hover({ 2, 4 }, "value input: Int", " Parameter ", "@variable.parameter.nieve")

local reference = hover_window_at({ 1, 0 })
assert(vim.api.nvim_win_get_config(reference).title[1][1] == " Syntax reference ")
local reference_buf = vim.api.nvim_win_get_buf(reference)
local reference_text = table.concat(vim.api.nvim_buf_get_lines(reference_buf, 0, -1, false), "\n")
assert(reference_text:find("Declare a function", 1, true), reference_text)
assert(reference_text:find("fn identity(value input: Int) -> Int", 1, true), reference_text)
assert(vim.treesitter.get_parser(reference_buf):lang() == "markdown")
local reference_marks = vim.api.nvim_buf_get_extmarks(reference_buf,
    vim.api.nvim_create_namespace("nieve.hover"), 0, -1, { details = true })
assert(vim.iter(reference_marks):any(function(mark)
    return mark[4].hl_group == "@function.nieve"
end), vim.inspect(reference_marks))
vim.api.nvim_win_close(reference, true)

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

vim.api.nvim_buf_set_lines(buf, 0, -1, false, {
    "const PORT = #:UInt16(8080);",
    "fn sample() -> IndexMap<String, Vec<Int>> {",
    '    IndexMap ["cold": [1, 2]]',
    "}",
})
local map_hover = "A hash-based map in insertion order and the default for entry literals."
local list_hover = "A contiguous list and the default storage for element literals."
local unsigned_hover = "An unsigned integer with the width given in bits by its type name."
assert_hover({ 2, 15 }, map_hover, " Declaration ", "@type.nieve", true, true)
assert_hover({ 2, 32 }, list_hover, " Built-in type ", "@type.nieve", true, true)
assert_hover({ 3, 4 }, map_hover, " Declaration ", "@type.nieve", true, true)
assert_hover({ 1, 15 }, unsigned_hover, " Built-in type ", "@type.nieve", true, true)
assert_hover({ 2, 15 }, "nv::collections::IndexMap", " Declaration ", "@type.nieve", true, true)

vim.api.nvim_buf_set_lines(buf, 0, -1, false, {
    "struct Option { value: Int }",
    "fn make(_ value: Option) -> Int { value.value }",
})
assert(vim.wait(5000, function()
    local diagnostics = vim.diagnostic.get(buf)
    return #diagnostics == 1 and diagnostics[1].severity == vim.diagnostic.severity.WARN
end), vim.inspect(vim.diagnostic.get(buf)))
assert_hover({ 2, 18 }, "Shadows `nv::outcome::Option` from the prelude", " Declaration ", "@type.nieve",
    true, true)

vim.api.nvim_buf_set_lines(buf, 0, -1, false, {
    [[#[meta::doc(#:md("Returns **one** as an `Int`.\n\n```nieve\nconst ONE = 1;\n```"))]] .. "]",
    "fn one() -> Int { 1 }",
})
local doc_win = hover_window_at({ 2, 3 }, true)
assert(vim.api.nvim_win_get_config(doc_win).title[1][1] == " Declaration ")
local doc_buf = vim.api.nvim_win_get_buf(doc_win)
local doc_lines = vim.api.nvim_buf_get_lines(doc_buf, 0, -1, false)
assert(doc_lines[1] == "Returns **one** as an `Int`.", vim.inspect(doc_lines))
assert(vim.tbl_contains(doc_lines, "const ONE = 1;"), vim.inspect(doc_lines))
assert(vim.tbl_contains(doc_lines, "fn one() -> Int"), vim.inspect(doc_lines))
vim.treesitter.get_parser(doc_buf):parse(true)
local function assert_markdown_capture(column, name)
    local captures = vim.treesitter.get_captures_at_pos(doc_buf, 0, column)
    assert(vim.iter(captures):any(function(capture) return capture.capture == name end), vim.inspect(captures))
end
assert_markdown_capture(10, "markup.strong")
assert_markdown_capture(23, "markup.raw")
vim.api.nvim_win_close(doc_win, true)
assert_hover({ 1, 4 }, "Attaches Markdown documentation to a declaration.",
    " Declaration ", "@function.nieve", true, true)
assert_hover({ 1, 8 }, "Attaches Markdown documentation to a declaration.",
    " Declaration ", "@function.nieve", true, true)

local function attribute_items(line, character)
    vim.api.nvim_buf_set_lines(buf, 0, -1, false, { line, "fn one() -> Int { 1 }" })
    return assert(client:request_sync("textDocument/completion", {
        textDocument = { uri = vim.uri_from_bufnr(buf) },
        position = { line = 0, character = character },
    }, 3000, buf)).result
end
local attributes = attribute_items("#[]", 2)
local doc_attribute = assert(vim.iter(attributes):find(function(item)
    return item.label == "meta::doc"
end), vim.inspect(attributes))
assert(vim.iter(attributes):any(function(item)
    return item.label == "contract::calls_in_place" and item.detail:find("count: CallCount", 1, true)
end), vim.inspect(attributes))
assert(doc_attribute.detail == "pub attribute doc(_ text: Markdown);", vim.inspect(doc_attribute))
assert(doc_attribute.kind == 3 and doc_attribute.insertTextFormat == 2, vim.inspect(doc_attribute))
assert(doc_attribute.textEdit.newText == 'meta::doc(#:md("$1"))$0', vim.inspect(doc_attribute))
assert(vim.wait(3000, function()
    local diagnostics = vim.diagnostic.get(buf)
    return #diagnostics == 1 and diagnostics[1].message == "expected an attribute name after `#[`"
end))
vim.api.nvim_win_set_cursor(0, { 1, 2 })
vim.snippet.expand(doc_attribute.textEdit.newText)
local expanded = vim.api.nvim_buf_get_lines(buf, 0, 1, false)[1]
assert(expanded == '#[meta::doc(#:md(""))]', expanded)
assert(vim.snippet.active() and vim.api.nvim_win_get_cursor(0)[2] == expanded:find('""', 1, true),
    vim.inspect(vim.api.nvim_win_get_cursor(0)))
vim.snippet.stop()
vim.cmd.stopinsert()

local qualified = attribute_items("#[nv::meta::dooc]", 14)
assert(#qualified == 1 and qualified[1].label == "nv::meta::doc", vim.inspect(qualified))
local edit = qualified[1].textEdit
assert(edit.newText == 'nv::meta::doc(#:md("$1"))$0' and edit.range.start.character == 2
    and edit.range["end"].character == 16, vim.inspect(edit))
local existing_call = attribute_items('#[meta::doc(#:md("Keep this"))]', 8)
local existing_doc = assert(vim.iter(existing_call):find(function(item)
    return item.label == "meta::doc"
end), vim.inspect(existing_call))
assert(existing_doc.textEdit.newText == "meta::doc"
    and existing_doc.insertTextFormat == nil, vim.inspect(existing_doc))
local unclosed = attribute_items("#[", 2)
assert(vim.iter(unclosed):any(function(item)
    return item.label == "meta::doc" and item.textEdit.newText == 'meta::doc(#:md("$1"))]$0'
end), vim.inspect(unclosed))
vim.api.nvim_buf_set_lines(buf, 0, -1, false, source)

local custom_hover = function() end
local default_opts = vim.deepcopy(spec.opts)
default_opts.inlay_hints = nil
require(spec.main).setup(default_opts)
vim.api.nvim_create_autocmd("LspAttach", {
    once = true,
    callback = function(event)
        vim.keymap.set("n", "K", custom_hover, { buffer = event.buf, desc = "Custom K" })
        vim.lsp.inlay_hint.enable(true, { bufnr = event.buf })
    end,
})
vim.cmd("hide edit " .. vim.fn.fnameescape(vim.fn.tempname() .. ".nv"))
local custom_buf = vim.api.nvim_get_current_buf()
vim.api.nvim_buf_set_lines(custom_buf, 0, -1, false, source)
assert(vim.wait(5000, function()
    return #vim.lsp.get_clients({ name = "nieve", bufnr = custom_buf }) == 1
end))
assert(vim.wait(3000, function() return not vim.lsp.inlay_hint.is_enabled({ bufnr = custom_buf }) end),
    "hints should start disabled with the plugin defaults")
assert_hover({ 6, 4 }, "fn identity(value input: Int) -> Int", " Function ", "@function.nieve", true)
assert(vim.fn.maparg("K", "n", false, true).callback == custom_hover, "custom K mapping was replaced")
vim.api.nvim_buf_set_lines(custom_buf, 0, -1, false,
    vim.fn.readfile(root .. "/examples/semantics/valid/local_bindings.nv"))
assert_hover({ 7, 4 }, "let selected: Int", " Local binding ", "@keyword.nieve", true)

local package_src = root .. "/examples/packages/basic/src"
vim.cmd("hide edit " .. vim.fn.fnameescape(package_src .. "/main.nv"))
local source_win = vim.api.nvim_get_current_win()
local package_buf = vim.api.nvim_get_current_buf()
local package_client
assert(vim.wait(3000, function()
    package_client = vim.lsp.get_clients({ name = "nieve", bufnr = package_buf })[1]
    return package_client ~= nil
end), "package language server did not attach")
assert(package_client:supports_method("textDocument/codeAction"))
local original_lines = vim.api.nvim_buf_get_lines(package_buf, 0, -1, false)
local function import_action(line, expected, key)
    vim.api.nvim_win_set_cursor(source_win, { line, 5 })
    vim.lsp.buf.code_action()
    assert(vim.wait(3000, function() return vim.api.nvim_get_current_win() ~= source_win end),
        "quick-fix menu did not open")
    local menu_win = vim.api.nvim_get_current_win()
    assert(vim.api.nvim_win_get_config(menu_win).relative == "win")
    local lines = vim.api.nvim_buf_get_lines(0, 0, -1, false)
    assert(lines[1] == " › Import https_port from network::ports", vim.inspect(lines))
    assert(lines[3] == "   main.nv · line 1", vim.inspect(lines))
    assert(lines[4] == " + " .. expected, vim.inspect(lines))
    vim.api.nvim_feedkeys(vim.keycode(key), "mx", false)
    assert(vim.api.nvim_get_current_win() == source_win, "quick-fix menu did not return focus")
end
vim.api.nvim_buf_set_lines(package_buf, 0, 1, false, {})
local new_import = "#![scope::import(network::ports, members: [https_port])]"
local before_cancel = vim.api.nvim_buf_get_changedtick(package_buf)
import_action(3, new_import, "<Esc>")
assert(vim.api.nvim_buf_get_changedtick(package_buf) == before_cancel, "cancel applied the edit")
import_action(3, new_import, "<CR>")
assert(vim.deep_equal(vim.api.nvim_buf_get_lines(package_buf, 0, 3, false),
    { new_import, "", original_lines[3] }))
vim.api.nvim_buf_set_lines(package_buf, 0, 1, false, {
    "#![scope::import(network::ports, members: [http_port])]",
})
local merged_import = "#![scope::import(network::ports, members: [http_port, https_port])]"
import_action(4, merged_import, "<CR>")
assert(vim.api.nvim_buf_get_lines(package_buf, 0, 1, false)[1] == merged_import)
vim.api.nvim_buf_set_lines(package_buf, 0, -1, false, original_lines)
vim.bo[package_buf].modified = false
assert(vim.wait(3000, function() return vim.fn.foldlevel(3) > 0 end), "package source folds did not load")
vim.api.nvim_win_set_cursor(source_win, { 4, 4 })
vim.lsp.buf.references()
assert(vim.wait(3000, function() return vim.bo.buftype == "quickfix" end), "references list did not open")
local references = vim.fn.getqflist()
assert(#references == 3, vim.inspect(references))
vim.api.nvim_win_call(source_win, function()
    assert(vim.fn.foldclosed(3) == -1, "opening references folded the source window")
end)
vim.keymap.set("n", "q", "<cmd>cclose<cr>", { buffer = true })
vim.api.nvim_feedkeys("q", "x", false)
assert(vim.api.nvim_get_current_win() == source_win)
assert(vim.fn.foldclosed(3) == -1, "closing references folded the source window")
vim.lsp.buf.references()
assert(vim.wait(3000, function() return vim.bo.buftype == "quickfix" end), "references list did not reopen")
local ports = package_src .. "/network/ports.nv"
local target = assert(vim.iter(ipairs(vim.fn.getqflist())):find(function(_, item)
    return vim.api.nvim_buf_get_name(item.bufnr) == ports
end), "references list is missing the declaration")
vim.cmd.cc({ count = target })
assert(vim.api.nvim_buf_get_name(0) == ports)
assert(vim.wait(3000, function() return vim.fn.foldlevel(5) > 0 end), "reference target folds did not load")
assert(vim.fn.foldclosed(5) == -1, "reference target opened folded")
local quickfix_win = vim.fn.getqflist({ winid = 0 }).winid
vim.api.nvim_win_close(quickfix_win, true)
assert(vim.api.nvim_get_current_win() == source_win)
assert(vim.wo.foldmethod == "expr", "closing quickfix reset the source window's folding")
assert(vim.fn.foldclosed(5) == -1, "closing quickfix folded the reference target")

local upload = root .. "/examples/packages/upload_client/src/resume.nv"
vim.cmd("hide edit " .. vim.fn.fnameescape(upload))
local upload_buf = vim.api.nvim_get_current_buf()
assert(vim.wait(3000, function()
    return vim.lsp.get_clients({ name = "nieve", bufnr = upload_buf })[1] ~= nil
end), "upload package language server did not attach")
local function upload_position(text, advance)
    for row, line in ipairs(vim.api.nvim_buf_get_lines(upload_buf, 0, -1, false)) do
        local col = line:find(text, 1, true)
        if col then
            return { row, col - 1 + (advance or 0) }
        end
    end
    error("missing text: " .. text)
end
assert_hover(upload_position("UploadChunk(start:"), "UploadChunk(start: Int, end_exclusive: Int) throws InvalidRange",
    " Initializer ", "@variable.parameter.nieve", true)
assert_hover(upload_position("-> RetryPolicy", 3),
    "pub struct RetryPolicy {\n    pub let max_attempts: Int = 3,\n    pub var delay_ms: Int = STANDARD_RETRY_DELAY_MS,\n}",
    " Struct ", "@property.nieve", true)
assert_hover(upload_position("add(policy.delay_ms"),
    "Adds two signed 64-bit integers. Overflow is a defect.\n\nnv::op::add from nv::num\n\n```nieve\npub fn add(_ self: Int, _ rhs: Int) -> Int",
    " Operation ", "@function.nieve", true, true)

-- The checkout copy of a bundled source is analyzed as the bundled package, so opening it reports
-- no missing trusted permission on compiler attributes and navigation stays inside the checkout.
local scope_path = root .. "/copos/nv/src/lang/scope.nv"
vim.cmd("hide edit " .. vim.fn.fnameescape(scope_path))
local scope_buf = vim.api.nvim_get_current_buf()
local scope_client
assert(vim.wait(3000, function()
    scope_client = vim.lsp.get_clients({ name = "nieve", bufnr = scope_buf })[1]
    return scope_client ~= nil
end), "bundled scope file language server did not attach")
local scope_reference
for row, line in ipairs(vim.api.nvim_buf_get_lines(scope_buf, 0, -1, false)) do
    local column = line:find(": ModuleRef", 1, true)
    if column then
        scope_reference = { row - 1, column + 4 }
        break
    end
end
assert(scope_reference, "the scope declarations should mention ModuleRef")
local scope_definition = assert(scope_client:request_sync("textDocument/definition", {
    textDocument = { uri = vim.uri_from_bufnr(scope_buf) },
    position = { line = scope_reference[1], character = scope_reference[2] },
}, 3000, scope_buf)).result
scope_definition = scope_definition[1] or scope_definition
assert(vim.uri_to_fname(scope_definition.uri or scope_definition.targetUri)
    == root .. "/copos/nv/src/lang/refs.nv", vim.inspect(scope_definition))
assert(vim.wait(3000, function() return #vim.diagnostic.get(scope_buf) == 0 end),
    vim.inspect(vim.diagnostic.get(scope_buf)))

vim.cmd("hide edit " .. vim.fn.fnameescape(root .. "/copos/nv/src/collections.nv"))
local core_buf = vim.api.nvim_get_current_buf()
local core_client
assert(vim.wait(3000, function()
    core_client = vim.lsp.get_clients({ name = "nieve", bufnr = core_buf })[1]
    return core_client ~= nil
end), "bundled type file language server did not attach")
local primitive_line
for row, line in ipairs(vim.api.nvim_buf_get_lines(core_buf, 0, -1, false)) do
    if line == "pub type Vec<T>;" then
        primitive_line = row - 1
        break
    end
end
assert(primitive_line, "the bundled Vec declaration should be present")
vim.api.nvim_buf_set_lines(core_buf, primitive_line, primitive_line, false, { "#[]" })
local core_attributes = assert(core_client:request_sync("textDocument/completion", {
    textDocument = { uri = vim.uri_from_bufnr(core_buf) },
    position = { line = primitive_line, character = 2 },
}, 3000, core_buf)).result
local core_labels = vim.tbl_map(function(item) return item.label end, core_attributes)
table.sort(core_labels)
assert(vim.deep_equal(core_labels, {
    "compiler::lang", "compiler::primitive", "diagnostic::expect",
    "lint::allow", "lint::deny", "lint::warn", "meta::doc",
}), vim.inspect(core_attributes))

vim.cmd("hide edit " .. vim.fn.fnameescape(root .. "/examples/workspaces/resize/packages/app/copo.nv"))
local manifest_buf = vim.api.nvim_get_current_buf()
local manifest_client
assert(vim.wait(3000, function()
    manifest_client = vim.lsp.get_clients({ name = "nieve", bufnr = manifest_buf })[1]
    return manifest_client ~= nil
end), "package manifest language server did not attach")
local package_description = "Sets the name of the copo in `copo.nv`."
assert_hover({ 1, 4 }, package_description, " Syntax reference ", "@attribute.nieve", true, true)
assert_hover({ 1, 13 }, package_description, " Syntax reference ", "@attribute.nieve", true, true)
assert_hover({ 2, 13 }, "Adds a named dependency in `copo.nv`.",
    " Syntax reference ", "@attribute.nieve", true, true)
vim.api.nvim_buf_set_lines(manifest_buf, 1, 2, false, { "#![project::dep]" })
local manifest_items = assert(manifest_client:request_sync("textDocument/completion", {
    textDocument = { uri = vim.uri_from_bufnr(manifest_buf) },
    position = { line = 1, character = 15 },
}, 3000, manifest_buf)).result
assert(#manifest_items == 1 and manifest_items[1].label == "project::dependency", vim.inspect(manifest_items))
assert(manifest_items[1].kind == 3 and manifest_items[1].insertTextFormat == 2
    and manifest_items[1].detail:find("source: DependencySource", 1, true)
    and manifest_items[1].textEdit.newText == "project::dependency($1, source: $2)$0",
    vim.inspect(manifest_items))
assert(vim.wait(3000, function()
    local diagnostics = vim.diagnostic.get(manifest_buf)
    return #diagnostics == 1
        and diagnostics[1].message == "expected `copo` or `dependency` after `project::`"
end), vim.inspect(vim.diagnostic.get(manifest_buf)))

local permission_prefix = "#![project::copo(app, permissions: [."
vim.api.nvim_buf_set_lines(manifest_buf, 0, 1, false, { permission_prefix .. "])]" })
local permission_items = assert(manifest_client:request_sync("textDocument/completion", {
    textDocument = { uri = vim.uri_from_bufnr(manifest_buf) },
    position = { line = 0, character = #permission_prefix },
}, 3000, manifest_buf)).result
assert(vim.deep_equal(vim.tbl_map(function(item) return item.label end, permission_items), {
    "Intrinsics",
    "LangItems",
}), vim.inspect(permission_items))

-- The runner package declares its CLI host APIs in nieve.jsonc.
local published = {}
vim.api.nvim_create_autocmd("DiagnosticChanged", {
    callback = function(event) published[event.buf] = true end,
})
for _, name in ipairs({ "deploy", "echo" }) do
    vim.cmd("hide edit " .. vim.fn.fnameescape(root .. "/examples/run/src/" .. name .. ".nv"))
    local run_buf = vim.api.nvim_get_current_buf()
    assert(vim.wait(5000, function()
        local client = vim.lsp.get_clients({ name = "nieve", bufnr = run_buf })[1]
        if not client then
            return false
        end
        local namespace = vim.lsp.diagnostic.get_namespace(client.id)
        return published[run_buf] and #vim.diagnostic.get(run_buf, { namespace = namespace }) == 0
    end), name .. ": " .. vim.inspect(vim.diagnostic.get(run_buf)))
end

-- Inline Markdown code gutters consume additional display columns. Preserve
-- the full declaration when it fits, and grow the height when it must wrap.
vim.cmd("hide edit " .. vim.fn.fnameescape(root .. "/examples/run/src/deploy.nv"))
local render_opts = {}
dofile(root .. "/.lazy.lua")[2].opts(nil, render_opts)
local function check_documented_hover(cursor, declaration)
    local source = vim.api.nvim_get_current_win()
    local popup_win = hover_window_at(cursor, true)
    local popup_buf = vim.api.nvim_win_get_buf(popup_win)
    local lines = vim.api.nvim_buf_get_lines(popup_buf, 0, -1, false)
    assert(vim.tbl_contains(lines, declaration), vim.inspect(lines))
    local width = vim.api.nvim_win_get_width(popup_win)
    local expected = math.min(76, vim.api.nvim_win_get_width(source) - 2,
        vim.fn.strdisplaywidth("  │ " .. declaration))
    assert(width >= expected, "hover width " .. width .. " is smaller than " .. expected)

    -- Reproduce render-markdown's inline decorations and nowrap adjustment
    -- without depending on the optional plugin being installed in CI.
    local markdown = vim.treesitter.get_parser(popup_buf, "markdown"):parse()[1]
    local marks = require("nieve.markdown").render({ buf = popup_buf, root = markdown:root() })
    local ns = vim.api.nvim_create_namespace("nieve.hover.render-test")
    for _, mark in ipairs(marks) do
        vim.api.nvim_buf_set_extmark(popup_buf, ns, mark.start_row, mark.start_col, mark.opts)
    end
    vim.wo[popup_win].wrap = false
    render_opts.on.render({ buf = popup_buf, win = popup_win })
    assert(vim.wo[popup_win].wrap)
    assert(vim.api.nvim_win_get_height(popup_win) >= math.min(12, vim.api.nvim_win_text_height(popup_win, {}).all))
    vim.api.nvim_win_close(popup_win, true)
end
check_documented_hover({ 20, 6 }, "pub fn println(_ value: Environment) -> Unit")
check_documented_hover({ 15, 5 }, "    tag: Option<String> = .None")
local columns = vim.o.columns
vim.o.columns = 44
check_documented_hover({ 20, 6 }, "pub fn println(_ value: Environment) -> Unit")
vim.o.columns = columns

print("Nieve highlighting, hover, definition, document highlights, folding, selection ranges, completion, inlay hints, code actions, and unsaved diagnostics passed")
