import { defineConfig } from 'vitest/config'
export default defineConfig({
  test: {
    // the hosted page's Worker and the engine bridge's channels; the Rust app's tests are `cargo test --workspace` in native/
    include: ['worker/test/**/*.test.ts', 'native/web/**/*.test.ts'],
  },
})
