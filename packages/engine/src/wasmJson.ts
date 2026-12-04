/**
 * Typed FFI boundary for JSON payloads serialized by our verified Rust `labyrinth-wasm` crate.
 */
// oxlint-disable-next-line typescript/no-unnecessary-type-parameters
export const parseWasmJson = <T>(raw: string): T => {
  const parsed: unknown = JSON.parse(raw);
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return parsed as T;
};
