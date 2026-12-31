declare module 'nieve:docs' {
  export interface Subject {
    readonly id: string
    readonly name: string
  }
  export interface Declaration extends Subject {
    readonly kind: 'function' | 'method' | 'struct' | 'enum' | 'constant' | 'trait' | 'type'
    readonly module: string
    readonly owner: string | null
  }
  export interface Page {
    readonly id: string
    readonly title: string
    readonly description: string
  }
  export interface Query {
    /** Modules with public declarations in this copo. */
    modules(): readonly Subject[]
    /** Public declaration families defined in a module. */
    declarations(module: string): readonly Declaration[]
    /** Public inherent methods of a type. */
    methods(owner: string): readonly Declaration[]
    /** Reference pages in this copo, including concepts and generated topics. */
    references(): readonly Page[]
  }
  export const query: Query

  export interface Group {
    title: string
    expanded?: boolean
    items: readonly Item[]
  }
  export type Item =
    | ({ kind: 'group' } & Group)
    | { kind: 'reference', id: string, label?: string }
    | { kind: 'rest' }

  export interface Config {
    title?: string
    navigation?: Record<string, { title: string, items: readonly Item[] }>
  }
  export interface Context {
    copo: { readonly name: string }
    query: Query
  }
  export function defineConfig(config: Config | ((context: Context) => Config)): Config
  export function group(options: Group): Item
  export function reference(id: string, options?: { label?: string }): Item
  /** Include pages without an explicit placement in this tree. */
  export function rest(): Item
}
