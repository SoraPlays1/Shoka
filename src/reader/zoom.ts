/** How a page is drawn: `scale` times its size, moved by `x` and `y`. */
export interface View {
  scale: number;
  x: number;
  y: number;
}
export interface Spot {
  x: number;
  y: number;
}
export interface Size {
  width: number;
  height: number;
}
export interface Box extends Size {
  left: number;
  top: number;
}

export const WHOLE: View = { scale: 1, x: 0, y: 0 };
const MOST = 6;

const between = (n: number, least: number, most: number) => Math.min(Math.max(n, least), most);
/** Close to the normal size counts as that, because nobody can hit it exactly with a mouse wheel. */
export const allowed = (scale: number) => (scale < 1.03 ? 1 : Math.min(scale, MOST));

/** Changes the size so that what is now at `from` ends up at `to`. */
export function resized(view: View, scale: number, from: Spot, to: Spot = from): View {
  const by = scale / view.scale;
  return { scale, x: to.x - (from.x - view.x) * by, y: to.y - (from.y - view.y) * by };
}

/** Moves the page back if it left more of the window empty than it has to. `page` is where it is at its normal size. */
export function inside(view: View, page: Box, seen: Size): View {
  if (view.scale === 1) return WHOLE;
  const along = (at: number, start: number, length: number, room: number) => {
    const most = -start * view.scale;
    const least = most + room - length * view.scale;
    return least > most ? (least + most) / 2 : between(at, least, most);
  };
  return { scale: view.scale, x: along(view.x, page.left, page.width, seen.width), y: along(view.y, page.top, page.height, seen.height) };
}
