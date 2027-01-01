/// <reference types="vite-plus/client" />
/// <reference types="@solidjs/vite-plugin/virtual-modules" />
/// <reference types="@solidjs/vite-plugin/boundary-modules" />

declare module '*.module.css' {
  const classes: Readonly<Record<string, string>>;
  export default classes;
}

declare module '*.css';

declare module '*.svelte' {
  const component: import('svelte').Component<Record<string, unknown>>;
  export default component;
}
