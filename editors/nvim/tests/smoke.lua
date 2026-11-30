local root = vim.uv.cwd()
local spec = dofile(root .. "/.lazy.lua")[1]
vim.opt.runtimepath:prepend(spec.dir)
vim.cmd.filetype("on")
require(spec.main).setup(spec.opts)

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

local params = {
    textDocument = { uri = vim.uri_from_bufnr(buf) },
    position = { line = 5, character = 4 },
}
local hover = assert(client:request_sync("textDocument/hover", params, 3000, buf))
assert(hover.result.contents.value == "function identity(value input: Int) -> Int")
local definition = assert(client:request_sync("textDocument/definition", params, 3000, buf))
assert(definition.result.uri == params.textDocument.uri)
assert(definition.result.range.start.line == 0)
assert(definition.result.range.start.character == 9)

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
print("Nieve highlighting, LSP hover and definition, and unsaved diagnostics passed")
