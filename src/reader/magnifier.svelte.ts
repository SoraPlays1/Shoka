import { flushSync } from "svelte";
import { app } from "../lib/app.svelte";
import { allowed, inside, resized, WHOLE, type Spot, type View } from "./zoom";

/**
 * Zooming in on a manga page. A page that fits the window is drawn bigger and moved about. A vertical strip is made wider instead,
 * so that it still scrolls. Each handler returns whether it has dealt with the event.
 */
export class Magnifier {
  view = $state.raw<View>(WHOLE);
  /** Whether to move there smoothly, as after a click, or to follow the hand. */
  glides = $state(false);
  dragging = $state(false);
  private pressed: Spot | null = null;
  /** The part of a pixel the last scroll left out. Without it a strip would lag behind the hand. */
  private rest: Spot = { x: 0, y: 0 };

  /** Only one of the two is there at a time, or neither if there is nothing to zoom in on. */
  constructor(
    private readonly sheet: () => HTMLElement | null | undefined,
    private readonly strip: () => HTMLElement | null | undefined,
  ) {}

  get scale() {
    return this.strip() ? app.magnifier.strip : this.view.scale;
  }
  get usable() {
    return !!(this.strip() ?? this.sheet());
  }

  toggle() {
    if (app.magnifier.on) this.whole();
    app.magnifier.on = !app.magnifier.on;
  }

  /** Another page starts at its normal size. */
  turned() {
    this.glides = false;
    this.view = WHOLE;
  }

  /** After the window changed. */
  refit() {
    this.glides = false;
    if (this.sheet()) this.show(this.view);
  }

  /** A strip that is wider than the window starts in its middle. */
  center() {
    const strip = this.strip();
    const slot = strip?.querySelector("[data-page]")?.getBoundingClientRect();
    if (!strip || !slot) return;
    const seen = strip.getBoundingClientRect();
    strip.scrollBy({ left: slot.left + slot.width / 2 - seen.left - strip.clientWidth / 2 });
  }

  wheel(e: WheelEvent): boolean {
    // Without Ctrl a strip scrolls as always.
    if (!this.usable || (!e.ctrlKey && (this.strip() || !app.magnifier.on))) return false;
    e.preventDefault();
    // Pinching on a touchpad arrives as Ctrl and scrolling, in much smaller steps than a wheel's.
    const pinch = e.ctrlKey && Math.abs(e.deltaY) < 50;
    const spot = this.spot(e);
    this.glides = false;
    this.resize(this.scale * Math.exp(-e.deltaY * (pinch ? 0.01 : 0.002)), spot, spot);
    if (e.ctrlKey) app.magnifier.on = this.scale > 1;
    return true;
  }

  click(e: MouseEvent): boolean {
    if (this.dragging) {
      this.dragging = false;
      return true;
    }
    if (!app.magnifier.on || !this.usable) return false;
    if (this.scale > 1) this.whole();
    else {
      this.glides = true;
      this.resize(this.strip() ? 1.75 : 2.5, this.spot(e), this.middle());
    }
    return true;
  }

  key(e: KeyboardEvent): boolean {
    if (!this.usable || e.altKey || e.metaKey) return false;
    const by = { "+": 1.25, "=": 1.25, "-": 0.8 }[e.key];
    if (by) {
      this.glides = true;
      this.resize(this.scale * by, this.middle(), this.middle());
      app.magnifier.on = this.scale > 1;
    } else if (e.key === "0" && this.scale > 1) {
      this.whole();
      app.magnifier.on = false;
    } else if (e.ctrlKey) return false;
    // By its place, so that it also works on an Arabic keyboard.
    else if (e.code === "KeyZ" || (e.key === "Escape" && app.magnifier.on)) this.toggle();
    else return this.scale > 1 && this.arrow(e.key);
    return true;
  }

  private arrow(key: string): boolean {
    const step = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[key];
    if (!step || (this.strip() && step[1])) return false;
    this.glides = true;
    this.move(step[0] * 120, step[1] * 120);
    return true;
  }

  press(e: PointerEvent) {
    this.dragging = false;
    this.rest = { x: 0, y: 0 };
    this.pressed = e.button === 0 && this.scale > 1 ? { x: e.clientX, y: e.clientY } : null;
  }

  drag(e: PointerEvent, stage: HTMLElement) {
    if (!this.pressed) return;
    // Let go where this window couldn't see it.
    if (!(e.buttons & 1)) {
      this.pressed = null;
      this.dragging = false;
      return;
    }
    const [x, y] = [e.clientX - this.pressed.x, e.clientY - this.pressed.y];
    if (!this.dragging) {
      // A hand moves a little during a click.
      if (Math.hypot(x, y) < 5) return;
      this.dragging = true;
      // Then the click that ends it arrives here too, wherever the mouse is by then.
      stage.setPointerCapture(e.pointerId);
    }
    this.glides = false;
    this.move(x, y);
    this.pressed = { x: e.clientX, y: e.clientY };
  }

  private whole() {
    this.glides = true;
    this.resize(1, this.middle(), this.middle());
  }

  private move(x: number, y: number) {
    const strip = this.strip();
    if (!strip) return this.show({ ...this.view, x: this.view.x + x, y: this.view.y + y });
    const [left, top] = [strip.scrollLeft + this.rest.x - x, strip.scrollTop + this.rest.y - y];
    strip.scrollTo(left, top);
    // More than a pixel means that it reached an edge.
    const part = (n: number) => (Math.abs(n) < 1 ? n : 0);
    this.rest = { x: part(left - strip.scrollLeft), y: part(top - strip.scrollTop) };
  }

  private resize(scale: number, from: Spot, to: Spot) {
    scale = allowed(scale);
    const strip = this.strip();
    if (!strip) return this.show(resized(this.view, scale, from, to));
    const { left, top } = strip.getBoundingClientRect();
    const slots = [...strip.querySelectorAll("[data-page]")];
    const slot = slots.findLast((s) => s.getBoundingClientRect().top <= top + from.y) ?? slots[0];
    const before = slot.getBoundingClientRect();
    const [across, down] = [(left + from.x - before.left) / before.width, (top + from.y - before.top) / before.height];
    app.magnifier.strip = scale;
    flushSync();
    const after = slot.getBoundingClientRect();
    strip.scrollBy(after.left + across * after.width - left - to.x, after.top + down * after.height - top - to.y);
  }

  private show(view: View) {
    const sheet = this.sheet();
    if (!sheet) return;
    const pages = [...sheet.children] as HTMLElement[];
    const left = Math.min(...pages.map((p) => p.offsetLeft));
    const top = Math.min(...pages.map((p) => p.offsetTop));
    const width = Math.max(...pages.map((p) => p.offsetLeft + p.offsetWidth)) - left;
    const height = Math.max(...pages.map((p) => p.offsetTop + p.offsetHeight)) - top;
    this.view = inside(view, { left, top, width, height }, { width: sheet.offsetWidth, height: sheet.offsetHeight });
  }

  /** The window the page is seen through. The sheet itself is no measure, because it grows with the page. */
  private window() {
    return (this.strip() ?? this.sheet()!.parentElement!).getBoundingClientRect();
  }
  private spot(e: MouseEvent): Spot {
    const { left, top } = this.window();
    return { x: e.clientX - left, y: e.clientY - top };
  }
  private middle(): Spot {
    const { width, height } = this.window();
    return { x: width / 2, y: height / 2 };
  }
}
