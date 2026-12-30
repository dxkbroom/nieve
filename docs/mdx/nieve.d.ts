declare module "nieve:docs" {
  export interface Declaration {
    name: string
    signature: string
    source: string
  }
  export interface SourceFile {
    name: string
    code: string
    diagnostics: string[]
  }
  /** Look up a callable visible from the example module. Returns its signature and source location. */
  export function declaration(name: string): Declaration
  /** Read the checked Nieve package, including its manifest, in source order. */
  export function files(project: string): readonly SourceFile[]
}

declare namespace JSX {
  interface Element {}
}
/** Show a callable signature and the location of its declaration. */
declare function Signature(props: {value: import("nieve:docs").Declaration}): JSX.Element
/** Display a checked project with file tabs and optional highlighted lines. */
declare function CodeView(props: {
  title: string
  files: readonly import("nieve:docs").SourceFile[]
  /** Project-relative path of the initially selected file. */
  active?: string
  /** Height of the code viewer in pixels. */
  height?: number
  diagnostics?: boolean
  /** One-based line numbers to emphasize. */
  highlights?: number[]
}): JSX.Element
/** Check an inline Nieve example and display the resulting diagnostics. */
declare function File(props: {name: string, expect?: string}): JSX.Element
/** List related reference topics in reading order. */
declare function Related(props: {topics: readonly string[]}): JSX.Element
/** Include this section in the agent reference. */
declare function Agent(props: {}): JSX.Element
/** Include this section in the human reference. */
declare function Human(props: {}): JSX.Element

interface MDXContentProps {
  components?: Partial<MDXProvidedComponents>
}
interface MDXProvidedComponents {
  CodeView: typeof CodeView
  File: typeof File
  Signature: typeof Signature
  Related: typeof Related
  Human: typeof Human
  Agent: typeof Agent
}

declare module "nieve-docs/jsx-runtime" {
  export namespace JSX {
    interface Element {}
    interface IntrinsicElements {
      [tag: string]: unknown
    }
  }
}
