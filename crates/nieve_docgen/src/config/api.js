export const query = {
  modules: () => Catalog.modules,
  references: () => Catalog.references,
  declarations: (module) => Catalog.declarations.filter(item => item.module === module),
  methods: (owner) => Catalog.declarations.filter(item => item.owner === owner),
}

export function defineConfig(input) {
  const config = typeof input === 'function' ? input({ copo: Catalog.copo, query }) : input
  const { navigation, ...options } = config
  return {
    ...options,
    trees: Object.entries(navigation ?? {
      reference: { title: 'Reference', items: [rest()] },
    }).map(([id, tree]) => ({ ...tree, id })),
  }
}

export const group = options => ({ ...options, kind: 'group' })
export const reference = (id, options = {}) => ({ ...options, kind: 'reference', id })
export const rest = () => ({ kind: 'rest' })
