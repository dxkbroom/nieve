local spec = vim.fs.find(".lazy.lua", { upward = true, path = vim.uv.cwd() })[1]
local root = vim.fs.dirname(spec)

return {
    {
        name = "nieve",
        dir = root .. "/editors/nvim",
        main = "nieve",
        lazy = false,
        keys = {
            { "<leader>uI", "<cmd>NieveInlayHints<cr>", ft = "nieve", desc = "Toggle Nieve inlay hints" },
        },
        opts = {
            cmd = { root .. "/target/debug/nieve", "lsp", "start" },
            lsp = vim.fn.executable(root .. "/target/debug/nieve") == 1,
            parser_path = root .. "/target/nvim/nieve.so",
            inlay_hints = true,
        },
    },
    {
        "nvim-tree/nvim-web-devicons",
        opts = {
            override_by_extension = {
                nv = {
                    icon = vim.fn.nr2char(0xf0717), -- Nerd Fonts snowflake
                    color = "#7dcfff",
                    cterm_color = "117",
                    name = "Nieve",
                },
            },
        },
    },
}
