import { vi } from "vitest";
import "@testing-library/jest-dom/vitest";

// The bindings pass `invoke` its args and options even when they are
// undefined. Drop those, so a test checks a command and its args alone.
const invoke = vi.hoisted(() => new Proxy(vi.fn(), {
  apply: (fn, self, args: unknown[]) => {
    while (args.length > 0 && args.at(-1) === undefined) args = args.slice(0, -1);
    return Reflect.apply(fn, self, args);
  },
}));

// Mock Tauri APIs for tests (no backend in Vitest)
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class<T> {
    onmessage: (message: T) => void;
    constructor(onmessage: (message: T) => void) {
      this.onmessage = onmessage;
    }
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
  emit: vi.fn(),
}));

// jsdom doesn't implement these; Select scrolls its options into view, Settings
// lights up a searched-for row and Popover re-places itself when its panel resizes.
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = () => {};
}
if (!Element.prototype.animate) {
  Element.prototype.animate = () => ({ cancel() {} }) as Animation;
}
if (!globalThis.ResizeObserver) {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
}

// jsdom declares these but complains when they are called, so assign unconditionally.
window.scrollTo = () => {};
HTMLCanvasElement.prototype.getContext = () => null;
