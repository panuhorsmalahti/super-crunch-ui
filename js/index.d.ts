export interface Mismatch {
  /** Where, as a CSS-like path from the root. */
  path: string;
  what: string;
  expected: unknown;
  actual: unknown;
}

export interface MountOptions {
  /** Its contents are replaced once the app is ready. Nothing else may modify them. */
  root: Element;
  /**
   * Called when the DOM differs from what the app expects. Only in builds with
   * the `verify` feature. The default logs an error.
   */
  onMismatch?: (mismatches: Mismatch[], when: string) => void;
}

export interface App {
  /** Compare the whole DOM now. `null` if the app was built without `verify`. */
  verify(): Mismatch[] | null;
  destroy(): void;
  /** For debugging. */
  bridge: { counts(): { objects: number; callbacks: number } };
}

export function mount(
  source: string | URL | Response | BufferSource | WebAssembly.Module,
  options: MountOptions,
): Promise<App>;
