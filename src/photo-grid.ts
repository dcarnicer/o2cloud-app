/**
 * A grid of square cells that puts on the page only the rows in view
 * (design/fase4/README.md): Cámara's photos by month (tens of thousands of
 * them), a moment's, a place's or a person's, Personas' faces and Música's
 * album covers.
 *
 * The grid works out where every row goes (typed arrays, one pass over the
 * items) and draws only those that cross the scroller's view, plus one row
 * above and below; the rest is the height of an empty canvas. The rows go
 * when they leave the view (with what their cells asked for: `releaseCell`),
 * except the keyboard's, which stays so the grid keeps its Tab stop and the
 * focus. A month's header sticks to the top while its photos go by (one copy
 * on top, pushed up by the next header), and a rail on the right jumps to a
 * year.
 *
 * ARIA: a `grid` (named by the view) of `row`s with `gridcell`s, one Tab stop
 * (the keyboard's cell), the arrows inside; `aria-rowcount`, `aria-rowindex`
 * and `aria-colindex` say where a cell is though most rows aren't on the
 * page. A month's header is a row with one `columnheader` across it.
 *
 * What a cell shows, what is selected, what a click or a key does: the host
 * (main.ts) says, through `PhotoGridHost`.
 */

export interface GridGroup {
  /** Its own key («2026-12», «none»…). */
  key: string;
  /** «Diciembre de 2026». */
  label: string;
  /** «9 fotos y vídeos». */
  meta: string;
  /** The year rail's entry when this group starts one («2026», «Sin fecha»), or "". */
  rail: string;
  /** How many items it has: the items are in the groups' order. */
  count: number;
}

export interface PhotoGridHost {
  /** Fill `cell` (empty, with its role and place set) for item `index`. */
  renderCell(index: number, cell: HTMLElement): void;
  /** Item `index`'s cell leaves the page: what it asked for can be dropped. */
  releaseCell?(index: number, cell: HTMLElement): void;
  isSelected(index: number): boolean;
  /** The keyboard's item, or -1. */
  cursor(): number;
  click(index: number, event: MouseEvent): void;
  open(index: number): void;
  menu(index: number, event: MouseEvent): void;
}

export interface GridLayout {
  /** A cell's width, px: the least when cells stretch to fill the width. */
  size: number;
  /** Between cells, px. */
  gap: number;
  /** Under each cell, for its name (faces, albums), px. */
  caption: number;
  /** A cell's height above its caption, px, when it isn't as tall as it is
   * wide (faces keep theirs however wide the cells stretch). */
  height?: number;
  /** Cells stretch to fill the width (photos), or keep their size. */
  stretch: boolean;
  /** Whether items come in groups with headers and a year rail. */
  grouped: boolean;
  /** Whether the cells take a selection (photos; not faces or albums). */
  selectable: boolean;
}

/** A group's header, px (16 above the title, 10 below: the prototype's). */
const HEADER = 52;
/** Between a group's last row and the next header. */
const GROUP_GAP = 8;
/** Rows drawn beyond the view, above and below. */
const OVERSCAN_ROWS = 1;

export class PhotoGrid {
  readonly root: HTMLElement;
  private readonly scroller: HTMLElement;
  private readonly host: PhotoGridHost;
  private readonly canvas: HTMLElement;
  private readonly current: HTMLElement;
  private readonly rail: HTMLElement;
  private layout: GridLayout;
  private count = 0;
  private groups: GridGroup[] = [];

  // Where everything goes, worked out by `measure()`.
  private width = 0;
  private cols = 1;
  private cell = 0;
  private rowCount = 0;
  private rowTop = new Float64Array(0);
  /** The row's first item; -1 for a header. */
  private rowStart = new Int32Array(0);
  /** How many cells it has; 0 for a header. */
  private rowLength = new Int32Array(0);
  private rowGroup = new Int32Array(0);
  private itemRow = new Int32Array(0);
  /** Each group's header row. */
  private headerRow = new Int32Array(0);
  private total = 0;

  /** The rows on the page, by their index. */
  private readonly rows = new Map<number, HTMLElement>();
  private frame = 0;
  private railYear = "";
  private shownGroup = -2;
  private readonly resize: ResizeObserver;

  constructor(root: HTMLElement, scroller: HTMLElement, host: PhotoGridHost, layout: GridLayout) {
    this.root = root;
    this.scroller = scroller;
    this.host = host;
    this.layout = layout;
    root.classList.add("photo-grid");
    root.replaceChildren();

    // The sticky band: the month on top (a copy, for the eye) and the rail.
    const band = document.createElement("div");
    band.className = "photo-grid__band";
    this.current = document.createElement("div");
    this.current.className = "photo-grid__header photo-grid__current";
    this.current.setAttribute("aria-hidden", "true");
    this.rail = document.createElement("nav");
    this.rail.className = "photo-grid__rail";
    this.rail.setAttribute("aria-label", "Ir a un año");
    band.append(this.current, this.rail);

    this.canvas = document.createElement("div");
    this.canvas.className = "photo-grid__canvas";
    this.canvas.setAttribute("role", "grid");
    root.append(band, this.canvas);

    this.canvas.addEventListener("click", (event) => {
      const index = this.indexOf(event.target);
      if (index >= 0) this.host.click(index, event);
    });
    this.canvas.addEventListener("dblclick", (event) => {
      const index = this.indexOf(event.target);
      if (index >= 0) this.host.open(index);
    });
    this.canvas.addEventListener("contextmenu", (event) => {
      const index = this.indexOf(event.target);
      if (index < 0) return;
      event.preventDefault();
      event.stopPropagation();
      this.host.menu(index, event);
    });
    this.rail.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-group]");
      if (!button) return;
      event.stopPropagation();
      this.scrollToGroup(Number(button.dataset.group));
    });
    scroller.addEventListener("scroll", () => this.schedule(), { passive: true });
    this.resize = new ResizeObserver(() => {
      if (!this.visible()) return;
      const width = this.contentWidth();
      if (width !== this.width) this.relayout();
      else this.schedule();
    });
    this.resize.observe(root);
    this.resize.observe(scroller);
  }

  /** Show `count` items (in groups, if the layout has them), named `label`.
   * The scroller keeps its place: the host puts it back at the top for
   * another view. */
  set(count: number, groups: GridGroup[], label: string, layout: GridLayout) {
    this.count = count;
    this.groups = layout.grouped ? groups : [];
    this.layout = layout;
    this.root.classList.toggle("photo-grid--grouped", layout.grouped);
    this.root.classList.toggle("photo-grid--captions", layout.caption > 0);
    if (this.canvas.getAttribute("aria-label") !== label) this.canvas.setAttribute("aria-label", label);
    if (layout.selectable) this.canvas.setAttribute("aria-multiselectable", "true");
    else this.canvas.removeAttribute("aria-multiselectable");
    this.clearRows();
    this.renderRail();
    this.measure();
    this.render();
  }

  /** A new size for the cells (the status bar's slider): the item on top stays. */
  setSize(size: number) {
    if (size === this.layout.size) return;
    this.layout = { ...this.layout, size };
    this.relayout();
  }

  /** The cells on the page again: what they show changed (a thumbnail, an upload). */
  redraw() {
    for (const [index, row] of this.rows) {
      if (this.rowLength[index] === 0) continue;
      for (const cell of row.children) this.fillCell(cell as HTMLElement, Number((cell as HTMLElement).dataset.index), true);
    }
  }

  /** Selection and Tab stop, on the cells on the page. */
  refreshSelection() {
    const cursor = this.host.cursor();
    // The keyboard's row has to be on the page: it may have been scrolled away.
    if (cursor >= 0 && cursor < this.count && !this.rows.has(this.itemRow[cursor])) this.render();
    const stop = this.stopIndex();
    for (const row of this.rows.values()) {
      for (const child of row.children) {
        const cell = child as HTMLElement;
        if (cell.dataset.index == null) continue;
        const index = Number(cell.dataset.index);
        if (this.layout.selectable) cell.setAttribute("aria-selected", String(this.host.isSelected(index)));
        cell.tabIndex = index === stop ? 0 : -1;
      }
    }
  }

  /** The cell of item `index`, if it is on the page. */
  cellOf(index: number): HTMLElement | null {
    if (index < 0 || index >= this.count) return null;
    const row = this.rows.get(this.itemRow[index]);
    if (!row) return null;
    return row.children[index - this.rowStart[this.itemRow[index]]] as HTMLElement | null;
  }

  /** The item of a cell (or of what is in it), or -1. */
  indexOf(target: EventTarget | null): number {
    const cell = (target as HTMLElement | null)?.closest?.<HTMLElement>(".photo-grid__cell");
    if (!cell || !this.canvas.contains(cell)) return -1;
    return Number(cell.dataset.index ?? -1);
  }

  /** Where the arrows go from `from`: ← → one item (across rows and months),
   * ↑ ↓ the same column of the row above or below (the last cell of a shorter
   * one), Inicio and Fin the first and last, Re Pág and Av Pág a screenful. */
  target(from: number, key: string): number {
    if (!this.count) return -1;
    if (from < 0 || from >= this.count) return key === "ArrowUp" || key === "ArrowLeft" || key === "End" ? this.count - 1 : 0;
    switch (key) {
      case "ArrowLeft":
        return Math.max(0, from - 1);
      case "ArrowRight":
        return Math.min(this.count - 1, from + 1);
      case "Home":
        return 0;
      case "End":
        return this.count - 1;
      case "ArrowUp":
      case "ArrowDown":
        return this.vertical(from, key === "ArrowDown" ? 1 : -1, 1);
      case "PageUp":
      case "PageDown": {
        const rows = Math.max(1, Math.floor((this.scroller.clientHeight - HEADER) / (this.rowHeight() + this.layout.gap)));
        return this.vertical(from, key === "PageDown" ? 1 : -1, rows);
      }
      default:
        return from;
    }
  }

  /** Scroll so item `index` is in view, below the sticky header. */
  reveal(index: number) {
    if (index < 0 || index >= this.count) return;
    const row = this.itemRow[index];
    const top = this.origin() + this.rowTop[row];
    const bottom = top + this.rowHeight();
    const above = this.layout.grouped ? HEADER : 0;
    const view = this.scroller.scrollTop;
    if (top - above < view) this.scroller.scrollTop = Math.max(0, top - above - this.layout.gap);
    else if (bottom > view + this.scroller.clientHeight) this.scroller.scrollTop = bottom - this.scroller.clientHeight + this.layout.gap;
    this.render();
  }

  /** Put the keyboard's focus on item `index` (scrolled into view). */
  focus(index: number) {
    this.reveal(index);
    this.refreshSelection();
    this.cellOf(index)?.focus({ preventScroll: true });
  }

  /** The cell holding the grid's one Tab stop, for the host to focus. */
  stopCell(): HTMLElement | null {
    return this.cellOf(this.stopIndex());
  }

  /** How many elements the grid has on the page (for the harness). */
  nodes(): number {
    return this.root.getElementsByTagName("*").length + 1;
  }

  /** The items of the cells in view now (for the harness). */
  inView(): number[] {
    const out: number[] = [];
    const view = this.view();
    for (const [row, element] of this.rows) {
      if (this.rowLength[row] === 0) continue;
      const top = this.rowTop[row];
      if (top + this.rowHeight() <= view.top || top >= view.bottom) continue;
      for (const cell of element.children) out.push(Number((cell as HTMLElement).dataset.index));
    }
    return out;
  }

  // ---------- Layout ----------

  private visible(): boolean {
    return this.root.offsetParent !== null;
  }

  private contentWidth(): number {
    const style = getComputedStyle(this.root);
    return Math.max(0, this.root.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight));
  }

  private rowHeight(): number {
    return (this.layout.height ?? this.cell) + this.layout.caption;
  }

  /** Columns, cell size and every row's place. */
  private measure() {
    const { gap, stretch, size } = this.layout;
    this.width = this.contentWidth();
    const usable = Math.max(size, this.width);
    this.cols = Math.max(1, Math.floor((usable + gap) / (size + gap)));
    this.cell = stretch ? Math.floor(((usable - gap * (this.cols - 1)) / this.cols) * 100) / 100 : size;
    this.root.style.setProperty("--grid-cell", `${this.cell}px`);
    this.root.style.setProperty("--grid-cell-height", `${this.layout.height ?? this.cell}px`);
    this.root.style.setProperty("--grid-cols", String(this.cols));
    this.root.style.setProperty("--grid-gap", `${gap}px`);
    this.root.style.setProperty("--grid-caption", `${this.layout.caption}px`);
    this.root.style.setProperty("--grid-header", `${HEADER}px`);

    const groups = this.groups.length ? this.groups : [{ key: "", label: "", meta: "", rail: "", count: this.count }];
    const grouped = this.groups.length > 0;
    let rows = 0;
    for (const group of groups) rows += Math.ceil(group.count / this.cols) + (grouped ? 1 : 0);
    this.rowCount = rows;
    this.rowTop = new Float64Array(rows);
    this.rowStart = new Int32Array(rows);
    this.rowLength = new Int32Array(rows);
    this.rowGroup = new Int32Array(rows);
    this.itemRow = new Int32Array(this.count);
    this.headerRow = new Int32Array(groups.length);
    const step = this.rowHeight() + gap;
    let y = 0;
    let row = 0;
    let item = 0;
    groups.forEach((group, g) => {
      if (grouped) {
        if (g > 0) y += GROUP_GAP - gap;
        this.headerRow[g] = row;
        this.rowTop[row] = y;
        this.rowStart[row] = -1;
        this.rowLength[row] = 0;
        this.rowGroup[row] = g;
        row++;
        y += HEADER;
      }
      const end = Math.min(this.count, item + group.count);
      while (item < end) {
        const length = Math.min(this.cols, end - item);
        this.rowTop[row] = y;
        this.rowStart[row] = item;
        this.rowLength[row] = length;
        this.rowGroup[row] = g;
        this.itemRow.fill(row, item, item + length);
        item += length;
        row++;
        y += step;
      }
    });
    this.total = Math.max(0, y - (rows ? gap : 0));
    this.canvas.style.height = `${this.total}px`;
    this.canvas.setAttribute("aria-rowcount", String(rows));
    this.canvas.setAttribute("aria-colcount", String(this.cols));
  }

  /** Laid out again (a new width or size), with the item on top where it was. */
  private relayout() {
    const kept = this.anchor();
    this.clearRows();
    this.measure();
    if (kept) this.restore(kept);
    this.render();
  }

  /** The item at the top of the view and how far below the top it is. */
  private anchor(): { index: number; offset: number } | null {
    if (!this.count || !this.rowCount) return null;
    const view = this.view();
    let row = this.rowAt(view.top);
    while (row < this.rowCount && this.rowLength[row] === 0) row++;
    if (row >= this.rowCount) return null;
    return { index: this.rowStart[row], offset: this.rowTop[row] - view.top };
  }

  private restore(kept: { index: number; offset: number }) {
    if (kept.index >= this.count) return;
    const top = this.rowTop[this.itemRow[kept.index]] - kept.offset;
    this.scroller.scrollTop = Math.max(0, this.origin() + top);
  }

  /** Where the canvas starts in the scroller's content. */
  private origin(): number {
    return this.root.offsetTop + this.canvas.offsetTop;
  }

  /** The view, in the canvas's coordinates. */
  private view(): { top: number; bottom: number } {
    const top = this.scroller.scrollTop - this.origin();
    return { top, bottom: top + this.scroller.clientHeight };
  }

  /** The last row starting at or above `y` (binary search). */
  private rowAt(y: number): number {
    let low = 0;
    let high = this.rowCount - 1;
    if (high < 0) return 0;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (this.rowTop[mid] <= y) low = mid;
      else high = mid - 1;
    }
    return low;
  }

  private vertical(from: number, direction: 1 | -1, steps: number): number {
    const fromRow = this.itemRow[from];
    const column = from - this.rowStart[fromRow];
    let row = fromRow;
    let moved = 0;
    while (moved < steps) {
      let next = row + direction;
      while (next >= 0 && next < this.rowCount && this.rowLength[next] === 0) next += direction;
      if (next < 0 || next >= this.rowCount) break;
      row = next;
      moved++;
    }
    if (row === fromRow) return direction > 0 ? this.count - 1 : 0;
    return this.rowStart[row] + Math.min(column, this.rowLength[row] - 1);
  }

  private stopIndex(): number {
    const cursor = this.host.cursor();
    if (cursor >= 0 && cursor < this.count) return cursor;
    // No cursor yet: the first cell in view.
    let first = -1;
    for (const [row] of this.rows) {
      if (this.rowLength[row] && (first < 0 || this.rowStart[row] < first)) first = this.rowStart[row];
    }
    return first;
  }

  // ---------- Drawing ----------

  private schedule() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.render();
    });
  }

  private clearRows() {
    for (const [index, row] of this.rows) this.dropRow(index, row);
    this.rows.clear();
  }

  private dropRow(index: number, row: HTMLElement) {
    if (this.rowLength[index] && this.host.releaseCell) {
      for (const cell of row.children) this.host.releaseCell(Number((cell as HTMLElement).dataset.index), cell as HTMLElement);
    }
    row.remove();
  }

  /** The rows in view (and one more each way, and the keyboard's) on the page; the rest off it. */
  render() {
    if (this.frame) {
      cancelAnimationFrame(this.frame);
      this.frame = 0;
    }
    if (!this.rowCount) {
      this.clearRows();
      this.renderCurrent(-1, { top: 0, bottom: 0 });
      return;
    }
    const view = this.view();
    const margin = (this.rowHeight() + this.layout.gap) * OVERSCAN_ROWS;
    const first = this.rowAt(Math.max(0, view.top - margin));
    let last = first;
    while (last + 1 < this.rowCount && this.rowTop[last + 1] < view.bottom + margin) last++;
    const keep = new Set<number>();
    for (let row = first; row <= last; row++) keep.add(row);
    const cursor = this.host.cursor();
    if (cursor >= 0 && cursor < this.count) keep.add(this.itemRow[cursor]);
    // The focused cell's row too, while it has the focus.
    const focused = this.indexOf(document.activeElement);
    if (focused >= 0) keep.add(this.itemRow[focused]);

    for (const [index, row] of this.rows) {
      if (!keep.has(index)) {
        this.dropRow(index, row);
        this.rows.delete(index);
      }
    }
    // New rows go in their order among those already there (a screen
    // reader reads the page's order); those there don't move (one may
    // hold the focus).
    const order = [...keep].sort((a, b) => a - b);
    let before: HTMLElement | null = null;
    for (let i = order.length - 1; i >= 0; i--) {
      const index = order[i];
      let row = this.rows.get(index);
      if (!row) {
        row = this.makeRow(index);
        this.rows.set(index, row);
        this.canvas.insertBefore(row, before);
      }
      before = row;
    }
    if (this.layout.grouped) this.renderCurrent(this.rowAt(Math.max(0, view.top + 1)), view);
    const railHeight = `${Math.max(0, this.scroller.clientHeight - 16)}px`;
    if (this.rail.style.maxHeight !== railHeight) this.rail.style.maxHeight = railHeight;
    this.refreshSelection();
  }

  private makeRow(index: number): HTMLElement {
    const row = document.createElement("div");
    row.setAttribute("role", "row");
    row.setAttribute("aria-rowindex", String(index + 1));
    row.style.transform = `translateY(${this.rowTop[index]}px)`;
    if (this.rowLength[index] === 0) {
      row.className = "photo-grid__row photo-grid__row--header";
      const head = document.createElement("div");
      head.className = "photo-grid__header";
      head.setAttribute("role", "columnheader");
      head.setAttribute("aria-colspan", String(this.cols));
      this.fillHeader(head, this.groups[this.rowGroup[index]]);
      row.appendChild(head);
      return row;
    }
    row.className = "photo-grid__row";
    const start = this.rowStart[index];
    for (let i = 0; i < this.rowLength[index]; i++) {
      const cell = document.createElement("div");
      cell.setAttribute("role", "gridcell");
      cell.setAttribute("aria-colindex", String(i + 1));
      this.fillCell(cell, start + i, false);
      row.appendChild(cell);
    }
    return row;
  }

  private fillCell(cell: HTMLElement, index: number, again: boolean) {
    if (again) {
      this.host.releaseCell?.(index, cell);
      cell.replaceChildren();
      cell.removeAttribute("aria-label");
    }
    cell.className = "photo-grid__cell";
    cell.dataset.index = String(index);
    cell.tabIndex = -1;
    this.host.renderCell(index, cell);
  }

  private fillHeader(head: HTMLElement, group: GridGroup | undefined) {
    const title = document.createElement("span");
    title.className = "photo-grid__title";
    title.textContent = group?.label ?? "";
    const meta = document.createElement("span");
    meta.className = "photo-grid__meta";
    meta.textContent = group?.meta ?? "";
    head.replaceChildren(title, meta);
  }

  /** The sticky header: the group at the top of the view, pushed up by the next one's header. */
  private renderCurrent(row: number, view: { top: number; bottom: number }) {
    const group = row >= 0 && row < this.rowCount && this.groups.length ? this.rowGroup[row] : -1;
    this.current.classList.toggle("hidden", group < 0);
    if (group < 0) return;
    if (group !== this.shownGroup) {
      this.shownGroup = group;
      this.fillHeader(this.current, this.groups[group]);
    }
    const next = group + 1 < this.headerRow.length ? this.rowTop[this.headerRow[group + 1]] : Infinity;
    const push = Math.min(0, next - view.top - HEADER);
    this.current.style.transform = push ? `translateY(${push}px)` : "";
    // Above the first header (at the very top) the copy would cover nothing.
    this.current.classList.toggle("is-resting", view.top < this.rowTop[this.headerRow[group]] + 1);
    const year = this.yearOf(group);
    if (year !== this.railYear) {
      this.railYear = year;
      for (const button of this.rail.querySelectorAll<HTMLButtonElement>("button")) {
        if (button.dataset.year === year) button.setAttribute("aria-current", "true");
        else button.removeAttribute("aria-current");
      }
    }
  }

  private yearOf(group: number): string {
    for (let g = group; g >= 0; g--) if (this.groups[g]?.rail) return this.groups[g].rail;
    return "";
  }

  private renderRail() {
    this.railYear = "";
    this.shownGroup = -2;
    const entries = this.groups.flatMap((group, index) => (group.rail ? [{ year: group.rail, index }] : []));
    // A rail only when there is somewhere to jump to; its width comes out
    // of the cells' only then (the root's padding).
    this.rail.classList.toggle("hidden", entries.length < 2);
    this.root.classList.toggle("photo-grid--rail", entries.length >= 2);
    this.rail.replaceChildren(
      ...entries.map(({ year, index }) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "photo-grid__year";
        button.dataset.group = String(index);
        button.dataset.year = year;
        button.textContent = year;
        button.title = `Ir a ${year}`;
        return button;
      }),
    );
  }

  private scrollToGroup(group: number) {
    if (group < 0 || group >= this.headerRow.length) return;
    // Rounded up: the scroller takes whole pixels, and its header is then at the top, not one above.
    this.scroller.scrollTop = Math.ceil(this.origin() + this.rowTop[this.headerRow[group]]);
    this.render();
  }
}

