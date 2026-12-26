// Android startup: the system splash fades once the first screen has its content, not after a
// fixed delay. The library calls markFirstScreen() when its titles are on the page; the layout
// waits on firstScreen (with a cap, for a start on some other screen).
let resolve: () => void = () => {};
export const firstScreen = new Promise<void>((r) => (resolve = r));
export function markFirstScreen(): void {
  resolve();
}
