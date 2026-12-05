import type { Guide } from './model.ts';

const portFunction = 'pub function https_port() -> Int { 443 }';
const portCall = 'function listener_port() -> Int { https_port() }';
const appManifest = '#![project::package(app)]';
const workspaceMarker = '// This file marks the workspace root.';

const requestModule = {
  target: '.',
  files: {
    'src/main.nv': `#![scope::import(network::ports, members: [https_port])]

${portCall}`,
    'src/network/ports.nv': portFunction,
    'package.nv': appManifest,
  },
};

const workspaceModules = {
  target: 'packages/app',
  files: {
    'packages/app/src/main.nv': `#![scope::import(network::ports, members: [https_port])]

${portCall}`,
    'packages/app/package.nv': `${appManifest}
#![project::dependency(network, source: workspace())]`,
    'packages/network/src/ports.nv': portFunction,
    'packages/network/package.nv': '#![project::package(network)]',
    'workspace.nv': workspaceMarker,
  },
};

const logSource = `#![scope::import(nv::op, members: [concat])]

pub struct Label { name: String }

pub function render(_ label: Label) -> String {
    concat("http.", label.name)
}`;

export const modules: Guide = {
  slug: 'modules-packages-and-workspaces',
  title: 'Modules, Packages, and Workspaces',
  description: 'Move code between files and packages, then trace which imports and manifests connect it.',
  walkthroughs: {
    requests: {
      summary: 'Move a port policy from a single module to a sibling module, then share it from a workspace package.',
      explanation: 'A file owns its own declarations. When the declaration moves, an import connects the caller to the new module. A package dependency makes the package available before the file imports it.',
      detail: 'The spelling `network::ports` stays the same in these two examples. In the middle example it describes a directory and file within the app package. In the last it starts with the dependency’s package name.',
      probe: {
        title: 'Move one declaration through three layouts',
        prompt: 'Open the caller and the declaration in each version. Which file establishes each boundary?',
        examples: [
          {
            id: 'modules-port-single', label: 'One source file',
            code: `function https_port() -> Int { 443 }

${portCall}`,
            explanation: 'The declaration and call share one module scope.',
          },
          {
            id: 'modules-port-package', label: 'Two modules',
            project: requestModule,
            explanation: 'The import resolves to `src/network/ports.nv` within the current package and brings in the public function.',
            flow: ['package.nv', 'network::ports', 'https_port'],
          },
          {
            id: 'modules-port-workspace', label: 'Two workspace packages',
            project: workspaceModules,
            explanation: 'The caller now selects `src/ports.nv` in the `network` package. The app manifest declares that dependency.',
            flow: ['workspace.nv', 'app → network', 'ports.nv → https_port'],
          },
        ],
      },
    },
    text: {
      summary: 'Place a log-label type and its formatter in a module that another file can use.',
      explanation: 'Import public types with `types:` and functions with `members:`. A module alias can qualify both names without adding them directly to the caller’s scope.',
      detail: 'Both examples check the same package. Only the imports and their call sites change.',
      probe: {
        title: 'Choose how names enter a file',
        prompt: 'Which form makes the module provenance visible at the call site?',
        examples: [
          {
            id: 'modules-log-selective', label: 'Select a type and member',
            project: {
              target: '.',
              files: {
                'src/main.nv': `#![scope::import(text::labels, types: [Label])]
#![scope::import(text::labels, members: [render])]

function log_label() -> String {
    render(Label(name: "timeout"))
}`,
                'src/text/labels.nv': logSource,
                'package.nv': appManifest,
              },
            },
            explanation: '`Label` and `render` are brought directly into this file’s scope.',
          },
          {
            id: 'modules-log-alias', label: 'Use a module alias',
            project: {
              target: '.',
              files: {
                'src/main.nv': `#![scope::import(text::labels, as: Labels)]

function log_label() -> String {
    Labels::render(Labels::Label(name: "timeout"))
}`,
                'src/text/labels.nv': logSource,
                'package.nv': appManifest,
              },
            },
            explanation: '`Labels::` explicitly selects the owner of the function and the type.',
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'module-boundaries',
      title: 'Files, module paths, and local names',
      index: 'Trace a module path to a source file and find which names a sibling can see.',
      summary: 'Each source file owns a module. Within a package, paths are relative to `src/`, with directory components separated by `::` and the file extension omitted.',
      explanation: 'Sibling files have separate scopes. They can give local declarations the same name. A declaration that moves to a different file needs an explicit import at consumers.',
      probe: {
        title: 'Compare names in two modules',
        prompt: 'Can both files declare their own default port?',
        examples: [{
          id: 'modules-same-local-name', label: 'Keep separate local names',
          project: {
            target: '.',
            files: {
              'src/http.nv': 'function default_port() -> Int { 80 }',
              'src/https.nv': 'function default_port() -> Int { 443 }',
              'package.nv': appManifest,
            },
          },
          explanation: 'The two declarations belong to distinct modules. Each name is private to its file.',
        }],
      },
      reference: { label: 'Supported syntax and imports', path: 'syntax/overview' },
    },
    {
      id: 'visibility-and-imports',
      title: 'Public declarations and file-scoped imports',
      index: 'Separate exporting a declaration from importing it at the use site.',
      summary: 'Put `#![scope::import(...)]` before declarations in each file that uses the import. Select public function overloads and operations with `members:`, or public named types with `types:`.',
      explanation: 'Adding `pub` makes a declaration eligible for import. The import belongs to its own file and does not flow into a sibling module. Aliases let you qualify names to avoid local conflicts.',
      probe: {
        title: 'Check an import at both ends',
        prompt: 'Which change fixes each failed lookup?',
        examples: [
          {
            id: 'modules-import-working', label: 'Use a public import',
            project: requestModule,
            explanation: 'The declaration is public and the caller imports it.',
          },
          {
            id: 'modules-import-missing', label: 'Remove the import',
            project: {
              ...requestModule,
              files: { ...requestModule.files, 'src/main.nv': portCall },
            },
            explanation: 'The function remains public. The call in this file still needs the import.',
            diagnostics: ['nv::semantic::unknown_function'],
          },
          {
            id: 'modules-import-private', label: 'Import a private name',
            project: {
              ...requestModule,
              files: {
                ...requestModule.files,
                'src/main.nv': '#![scope::import(network::ports, members: [https_port])]',
                'src/network/ports.nv': portFunction.replace('pub ', ''),
              },
            },
            explanation: 'The import finds the module and its declaration, but that declaration is private.',
            diagnostics: ['nv::semantic::private_member'],
          },
        ],
      },
      reference: { label: 'Imports on supported types', path: 'syntax/struct' },
    },
    {
      id: 'package-roots',
      title: 'Package roots, source roots, and check targets',
      index: 'Find the package boundary and choose a file or package check.',
      summary: 'A directory containing `package.nv` defines a package. The default name is its directory name. A `project::package` directive can supply a name explicitly.',
      explanation: 'The package contains modules under `src/` and an optional `test/` tree. A nested manifest starts a separate package. An explicitly checked file outside those roots can be analyzed in isolation.',
      detail: 'Checking a package selects all its source and test modules for reporting. Checking a single source file uses its package context and selects just that file’s source diagnostics.',
      probe: {
        title: 'Choose which part of the package to check',
        prompt: 'Inspect the command in the checker output. Which source file is selected?',
        examples: [
          {
            id: 'modules-package-check', label: 'Check the package',
            project: requestModule,
            explanation: '`nieve check .` selects the package at its manifest and checks the modules under its source roots.',
          },
          {
            id: 'modules-file-check', label: 'Check the caller',
            project: { ...requestModule, target: 'src/main.nv' },
            explanation: 'The caller is still resolved with its package’s modules. The command selects the caller as the source to report.',
          },
        ],
      },
      reference: { label: 'Package declaration', path: 'syntax/package' },
    },
    {
      id: 'workspace-dependencies',
      title: 'Workspace discovery and dependencies',
      index: 'Use the workspace marker and a manifest dependency to reach another package.',
      summary: '`workspace.nv` groups packages directly below that directory or in its `packages/` directory. A package uses `project::dependency(name, source: workspace())` to depend on a named member.',
      explanation: 'The package manifest establishes availability. A source file still imports the module it uses. A dependency is named by its package declaration, or by its directory when it has no declared name.',
      detail: 'The bundled `nv` package is already available. Workspace checks can report unknown dependencies, duplicate names, cycles, nested workspaces, and invalid membership.',
      probe: {
        title: 'Diagnose a workspace dependency',
        prompt: 'Notice whether the compiler points at the import or the manifest.',
        examples: [
          {
            id: 'modules-workspace-dependency', label: 'Resolve a workspace member',
            project: workspaceModules,
            explanation: 'The app manifest resolves `network`, and the caller imports its `ports` module.',
          },
          {
            id: 'modules-workspace-unresolved', label: 'Name an absent package',
            project: {
              ...workspaceModules,
              files: {
                ...workspaceModules.files,
                'packages/app/src/main.nv': 'function listener_port() -> Int { 443 }',
                'packages/app/package.nv': `${appManifest}
#![project::dependency(missing, source: workspace())]`,
              },
            },
            explanation: 'Open the app’s `package.nv`. The checker can reject the dependency before any source file tries to import it.',
            diagnostics: ['nv::project::unknown_dependency'],
          },
        ],
      },
      reference: { label: 'Workspace dependencies', path: 'syntax/dependency' },
    },
  ],
};
