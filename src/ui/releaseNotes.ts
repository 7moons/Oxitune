/**
 * The small part of Markdown the release notes use
 * (.github/release-notes/*.md): headings written as a whole bold line,
 * paragraphs, "- " lists, **bold** and `code` (shown as plain text). Rendered with text nodes only.
 */

export type Block = { kind: 'heading' | 'paragraph'; text: string } | { kind: 'list'; items: string[] };

export function parseNotes(markdown: string): Block[] {
  const blocks: Block[] = [];
  for (const raw of markdown.replace(/\r\n/g, '\n').split('\n')) {
    const line = raw.trim().replace(/`([^`]*)`/g, '$1');
    if (!line) continue;
    // The download hint is for the GitHub release page.
    if (line.startsWith('Download the installer')) continue;
    const heading = /^(?:#+\s+(.*)|\*\*([^*]+)\*\*)$/.exec(line);
    if (heading) {
      blocks.push({ kind: 'heading', text: heading[1] ?? heading[2] });
    } else if (line.startsWith('- ')) {
      const last = blocks[blocks.length - 1];
      if (last?.kind === 'list') last.items.push(line.slice(2));
      else blocks.push({ kind: 'list', items: [line.slice(2)] });
    } else {
      blocks.push({ kind: 'paragraph', text: line });
    }
  }
  return blocks;
}

/** Splits on **bold**: odd positions are the bold parts. */
export function boldParts(text: string): string[] {
  return text.split(/\*\*([^*]+)\*\*/);
}

function fill(node: HTMLElement, text: string): HTMLElement {
  boldParts(text).forEach((part, i) => {
    if (!part) return;
    if (i % 2 === 0) {
      node.append(part);
    } else {
      const strong = document.createElement('strong');
      strong.textContent = part;
      node.append(strong);
    }
  });
  return node;
}

export function renderNotes(root: HTMLElement, blocks: Block[]): void {
  root.replaceChildren(
    ...blocks.map((block) => {
      if (block.kind === 'list') {
        const list = document.createElement('ul');
        list.append(...block.items.map((item) => fill(document.createElement('li'), item)));
        return list;
      }
      return fill(document.createElement(block.kind === 'heading' ? 'h2' : 'p'), block.text);
    })
  );
}
