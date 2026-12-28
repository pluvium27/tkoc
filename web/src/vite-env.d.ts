/// <reference types="svelte" />
/// <reference types="vite/client" />

declare module "*.webc?url" {
  const src: string;
  export default src;
}
