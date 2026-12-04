// Ambient declaration for Vite `?url` static asset imports used by wasmBrowser.ts
declare module '*?url' {
  const src: string;
  export default src;
}
