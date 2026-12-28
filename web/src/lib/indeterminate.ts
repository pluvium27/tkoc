/** Svelte action: keep a checkbox's `indeterminate` property in sync. */
export function indeterminate(node: HTMLInputElement, value: boolean) {
  node.indeterminate = value;
  return {
    update(next: boolean): void {
      node.indeterminate = next;
    }
  };
}
