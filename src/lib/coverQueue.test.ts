import { expect, test, vi } from "vitest";
import { distance, queueCover } from "./coverQueue";

test("distance is 0 on screen and grows outside it", () => {
  expect(distance(100, 300, 800)).toBe(0);
  expect(distance(-100, 50, 800)).toBe(0);
  expect(distance(900, 1100, 800)).toBe(100);
  expect(distance(-400, -200, 800)).toBe(200);
});

test("a removed tile doesn't stop the covers after it", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("document", { addEventListener: () => {} });
  vi.stubGlobal("innerHeight", 800);
  const tile = (top: number) =>
    ({ isConnected: true, getBoundingClientRect: () => ({ top, bottom: top + 200 }) }) as unknown as Element;
  const order: string[] = [];
  const load = (name: string) => async () => void order.push(name);
  queueCover(tile(2000), load("far"));
  queueCover(tile(900), load("near"));
  queueCover(null, load("removed"));
  queueCover(tile(0), load("on screen"));
  await vi.runAllTimersAsync();
  expect(order).toEqual(["on screen", "near", "far"]);
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
