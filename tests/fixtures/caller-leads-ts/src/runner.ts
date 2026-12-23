export interface Runner {
  open(): void;
}

export const runner = {
  open() {},
  start() {},
  close() {},
  idle() {},
};

export function tick() {}

export function unused() {}
