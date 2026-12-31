import { defineConfig, group, reference, rest } from 'nieve:docs'

export default defineConfig({
  navigation: {
    reference: {
      title: 'Reference',
      items: [
        group({
          title: 'Language server',
          items: [reference('cli::lsp::hover'), reference('cli::lsp::code_action')],
        }),
        rest(),
      ],
    },
  },
})
