// Las licencias (THIRD_PARTY_NOTICES.md), para leerlas en el teléfono: sin
// las marcas de Markdown ni las líneas cortadas a 80 (`npm run test:web`).

export interface Notice {
  title: boolean;
  text: string;
}

export function readNotices(markdown: string): Notice[] {
  return markdown
    .split(/\n{2,}/)
    .map((block) => block.replace(/^```.*$/gm, "").trim())
    .filter(Boolean)
    .map((block) => {
      const title = /^#+ (.+)$/.exec(block);
      if (title) return { title: true, text: plain(title[1]) };
      // Un punto de una lista, o una línea sangrada, empieza la suya.
      return { title: false, text: plain(block.replace(/\n(?![-*] |\s|\d+\. )/g, " ")) };
    });
}

const plain = (text: string) => text.replace(/\[([^\]]+)\]\(([^)]+)\)/g, "$1 ($2)").replace(/`([^`]+)`/g, "$1");
