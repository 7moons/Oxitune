/**
 * Just enough DOM to run the player-bar code against the HTML fixtures: the
 * project has no DOM library, and Bun parses HTML (HTMLRewriter) but offers no
 * tree or selectors. Selectors: comma lists, descendants, tag, #id, .class,
 * [attr] and [attr="value"]; anything else throws instead of matching nothing.
 */
import { readFileSync } from 'fs';
import { join } from 'path';

const PART = /^(?:([a-zA-Z][\w-]*)|#([\w-]+)|\.([\w-]+)|\[([\w-]+)(?:="([^"]*)")?\])/;
const VOID = new Set(['img', 'input', 'br', 'meta']);

function matchesCompound(el: FakeElement, compound: string): boolean {
  let rest = compound;
  while (rest) {
    const m = PART.exec(rest);
    if (!m) throw new Error(`unsupported selector: ${compound}`);
    const [all, tag, id, cls, attr, value] = m;
    if (tag && el.tagName !== tag.toUpperCase()) return false;
    if (id && el.getAttribute('id') !== id) return false;
    if (cls && !el.classList.contains(cls)) return false;
    if (attr && (value === undefined ? !el.hasAttribute(attr) : el.getAttribute(attr) !== value)) return false;
    rest = rest.slice(all.length);
  }
  return true;
}

export class FakeElement {
  readonly children: FakeElement[] = [];
  private readonly nodes: (FakeElement | string)[] = [];
  parentElement: FakeElement | null = null;
  readonly events: Event[] = [];
  clicks = 0;
  value: string | undefined;
  step: string | undefined;

  constructor(readonly tagName: string, private readonly attributes = new Map<string, string>()) {
    if (tagName === 'INPUT' || tagName === 'TP-YT-PAPER-SLIDER') {
      this.value = attributes.get('value') ?? '0';
      this.step = attributes.get('step') ?? '1';
    }
  }

  append(node: FakeElement | string): void {
    this.nodes.push(node);
    if (typeof node === 'string') return;
    node.parentElement = this;
    this.children.push(node);
  }

  /** Test helper: drops this element from the tree. */
  remove(): void {
    const parent = this.parentElement;
    if (!parent) return;
    parent.children.splice(parent.children.indexOf(this), 1);
    parent.nodes.splice(parent.nodes.indexOf(this), 1);
    this.parentElement = null;
  }

  get textContent(): string {
    return this.nodes.map((n) => (typeof n === 'string' ? n : n.textContent)).join('');
  }
  get src(): string {
    return this.getAttribute('src') ?? '';
  }
  get classList() {
    return { contains: (name: string) => (this.getAttribute('class') ?? '').split(/\s+/).includes(name) };
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null;
  }
  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value);
  }
  hasAttribute(name: string): boolean {
    return this.attributes.has(name);
  }

  matches(selectors: string): boolean {
    return selectors.split(',').some((selector) => {
      const chain = selector.trim().split(/\s+/);
      if (!matchesCompound(this, chain.pop()!)) return false;
      let ancestor = this.parentElement;
      while (chain.length && ancestor) {
        if (matchesCompound(ancestor, chain[chain.length - 1])) chain.pop();
        ancestor = ancestor.parentElement;
      }
      return chain.length === 0;
    });
  }
  closest(selectors: string): FakeElement | null {
    return this.matches(selectors) ? this : this.parentElement?.closest(selectors) ?? null;
  }
  private descendants(): FakeElement[] {
    return this.children.flatMap((c) => [c, ...c.descendants()]);
  }
  querySelectorAll(selectors: string): FakeElement[] {
    return this.descendants().filter((el) => el.matches(selectors));
  }
  querySelector(selectors: string): FakeElement | null {
    return this.querySelectorAll(selectors)[0] ?? null;
  }

  click(): void {
    this.clicks++;
  }
  dispatchEvent(event: Event): boolean {
    this.events.push(event);
    return true;
  }
}

export function loadFixture(name: 'player-bar-old' | 'player-bar-new') {
  const html = readFileSync(join(import.meta.dir, `${name}.html`), 'utf8').replace(/<!--[\s\S]*?-->/g, '');
  const root = new FakeElement('HTML');
  const open = [root];
  new HTMLRewriter()
    .on('*', {
      element(el) {
        const node = new FakeElement(el.tagName.toUpperCase(), new Map(el.attributes as unknown as Iterable<[string, string]>));
        open[open.length - 1].append(node);
        if (VOID.has(el.tagName)) return;
        open.push(node);
        el.onEndTag(() => void open.pop());
      },
      text(chunk) {
        if (chunk.text) open[open.length - 1].append(chunk.text);
      }
    })
    .transform(html);
  return {
    root,
    querySelector: (s: string) => root.querySelector(s),
    querySelectorAll: (s: string) => root.querySelectorAll(s),
    getElementById: (id: string) => root.querySelector(`#${id}`),
    /** The element a test is about; throws when the fixture lacks it. */
    get(selector: string): FakeElement {
      const el = root.querySelector(selector);
      if (!el) throw new Error(`fixture ${name} has no ${selector}`);
      return el;
    }
  };
}
