export const domains = {
  requests: 'Request configuration',
  text: 'Text processing',
} as const;

export type Domain = keyof typeof domains;

export const verbosityLevels = ['Quick', 'Guided', 'Detailed'] as const;
export type Verbosity = (typeof verbosityLevels)[number];

interface ExampleDetails {
  id: string;
  label: string;
  explanation: string;
  diagnostics?: string[];
  focus?: string;
  flow?: string[];
}

export type Example = ExampleDetails & (
  | { code: string }
  | { project: { target: string; files: Record<string, string> } }
);

export interface Probe {
  title: string;
  prompt: string;
  examples: [Example, ...Example[]];
}

interface Prose {
  summary: string;
  explanation?: string;
  detail?: string;
}

export interface Walkthrough extends Prose {
  probe: Probe;
}

export interface Section extends Prose {
  id: string;
  title: string;
  index: string;
  probe: Probe;
  reference?: { label: string; path: string };
}

export interface Guide {
  slug: string;
  title: string;
  description: string;
  walkthroughs: Record<Domain, Walkthrough>;
  sections: Section[];
}

export const requestFunction = `function extend(_ timeout: Int, by extra: Int) -> Int {
    add(timeout, extra)
}`;

export const textFunction = `#![scope::import(nv::op, members: [concat])]

function qualify(_ label: String, with prefix: String) -> String {
    concat(prefix, label)
}`;
