import { defineConfig, group, query, reference, rest } from 'nieve:docs'

const authored = new Set(query.references().map(page => page.id))
const syntax = [
  'overview', 'function', 'contract', 'deferred', 'parameter', 'call', 'lambda',
  'pipeline', 'composition', 'errors', 'operations', 'requirements', 'attribute',
  'test', 'lint', 'diagnostic_expect', 'documentation', 'lang_item', 'copo',
  'dependency', 'generics', 'traits', 'let', 'struct', 'enum', 'patterns', 'match',
  'loops', 'defer', 'methods', 'mutation', 'numeric', 'string', 'text', 'collection', 'comment',
]

export default defineConfig(({ copo }) => ({
  title: copo.name,
  navigation: {
    reference: {
      title: 'Reference',
      items: [
        group({
          title: 'Syntax',
          items: syntax.map(name => reference(`nv::syntax::${name}`)),
        }),
        group({
          title: 'Standard library',
          expanded: true,
          items: [
            group({
              title: 'Control flow',
              expanded: true,
              items: query.declarations('nv::control')
                .filter(fn => authored.has(fn.id))
                .map(fn => reference(fn.id)),
            }),
            group({
              title: 'Options and results',
              expanded: true,
              items: [
                reference('nv::outcome::Option'),
                reference('nv::outcome::Option::unwrap_or'),
                reference('nv::outcome::Result'),
              ],
            }),
          ],
        }),
        reference('nv::diagnostics', { label: 'Diagnostics' }),
        reference('nv::host::operations'),
        rest(),
      ],
    },
    errors: {
      title: 'Error handling',
      items: [
        reference('nv::control::try', { label: 'Capture an error' }),
        reference('nv::outcome::Result', { label: 'Inspect the result' }),
        reference('nv::control::try_report', { label: 'Preserve the report' }),
      ],
    },
  },
}))
