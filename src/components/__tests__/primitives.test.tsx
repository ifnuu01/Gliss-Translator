import { fireEvent, render, screen } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BrandMark, FOLDED_MONOLITH_G_PATH } from "../BrandMark";
import { GlidingSegmented } from "../GlidingSegmented";
import { ScrollMaskArea } from "../ScrollMaskArea";

describe("shared UI primitives", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders the locked Folded Monolith G vector in BrandMark", () => {
    const { container } = render(() => <BrandMark size={20} title="Glossa mark" />);
    const svg = screen.getByRole("img", { name: "Glossa mark" });
    expect(svg.getAttribute("width")).toBe("20");
    expect(svg.getAttribute("height")).toBe("20");
    const path = container.querySelector("path");
    expect(path?.getAttribute("d")).toBe(FOLDED_MONOLITH_G_PATH);

    const tiled = render(() => <BrandMark size={32} withTile />);
    expect(tiled.container.querySelector("rect")?.getAttribute("rx")).toBe("15");
    expect(tiled.container.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
  });

  it("glides and updates aria-checked on click and arrow keys in GlidingSegmented", () => {
    const onChange = vi.fn();
    function Harness() {
      const [val, setVal] = createSignal<"casual" | "formal">("casual");
      return (
        <GlidingSegmented
          id="tone-seg"
          ariaLabel="English tone"
          value={val()}
          onChange={(next) => {
            setVal(next);
            onChange(next);
          }}
          options={[
            { value: "casual", label: "Casual" },
            { value: "formal", label: "Formal" },
          ]}
        />
      );
    }

    render(() => <Harness />);
    const group = screen.getByRole("radiogroup", { name: "English tone" });
    const casualRadio = screen.getByRole("radio", { name: "Casual" });
    const formalRadio = screen.getByRole("radio", { name: "Formal" });

    expect(group.getAttribute("data-active-index")).toBe("0");
    expect(casualRadio.getAttribute("aria-checked")).toBe("true");
    expect(formalRadio.getAttribute("aria-checked")).toBe("false");

    fireEvent.click(formalRadio);
    expect(onChange).toHaveBeenCalledWith("formal");
    expect(group.getAttribute("data-active-index")).toBe("1");
    expect(formalRadio.getAttribute("aria-checked")).toBe("true");

    fireEvent.keyDown(formalRadio, { key: "ArrowLeft" });
    expect(onChange).toHaveBeenCalledWith("casual");
    expect(group.getAttribute("data-active-index")).toBe("0");
    expect(casualRadio.getAttribute("aria-checked")).toBe("true");
  });

  it("applies more-start and more-end scroll fade classes when scroll timeline is unsupported", () => {
    const originalCss = Object.getOwnPropertyDescriptor(globalThis, "CSS");
    Object.defineProperty(globalThis, "CSS", {
      value: { supports: () => false },
      configurable: true,
    });

    try {
      let scrollEl: HTMLDivElement | undefined;
      render(() => (
        <ScrollMaskArea
          id="test-scroller"
          role="region"
          tabIndex={0}
          ariaLabel="Scrollable sample"
          ref={(el) => {
            scrollEl = el;
          }}
        >
          <p>Sample scrollable content</p>
        </ScrollMaskArea>
      ));

      expect(scrollEl).toBeDefined();
      const el = scrollEl as HTMLDivElement;

      Object.defineProperty(el, "scrollHeight", { value: 400, configurable: true });
      Object.defineProperty(el, "clientHeight", { value: 160, configurable: true });
      Object.defineProperty(el, "scrollTop", { value: 0, writable: true, configurable: true });

      fireEvent.scroll(el);
      expect(el.classList.contains("more-start")).toBe(false);
      expect(el.classList.contains("more-end")).toBe(true);

      el.scrollTop = 80;
      fireEvent.scroll(el);
      expect(el.classList.contains("more-start")).toBe(true);
      expect(el.classList.contains("more-end")).toBe(true);

      el.scrollTop = 240;
      fireEvent.scroll(el);
      expect(el.classList.contains("more-start")).toBe(true);
      expect(el.classList.contains("more-end")).toBe(false);
    } finally {
      if (originalCss) {
        Object.defineProperty(globalThis, "CSS", originalCss);
      } else {
        Reflect.deleteProperty(globalThis, "CSS");
      }
    }
  });
});
